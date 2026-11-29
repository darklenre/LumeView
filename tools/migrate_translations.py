"""Builds src/i18n/translations.json, keyed by the Portuguese source text, from the english()
pairs of src/i18n.rs and the English-keyed src/translations.json, and checks every entry of
tests/fixtures/i18n_golden.json against the lookup that src/i18n/mod.rs performs."""
import json
import re
import sys

LANGUAGES = ('en', 'es', 'fr', 'it')


def unescape(body):
    out, i = [], 0
    while i < len(body):
        if body[i] != '\\':
            out.append(body[i])
            i += 1
            continue
        n = body[i + 1]
        if n == '\n':
            i += 2
            while i < len(body) and body[i] in ' \t\r\n':
                i += 1
            continue
        if n == 'u':
            j = body.index('}', i)
            out.append(chr(int(body[i + 3:j], 16)))
            i = j + 1
            continue
        out.append({'n': '\n', 't': '\t', '\\': '\\', '"': '"', "'": "'"}[n])
        i += 2
    return ''.join(out)


def pairs_of(source):
    start = source.index('let pairs = [')
    end = source.index('\n    ];', start)
    region = re.sub(r'//[^\n]*', '', source[start:end])
    literals = [unescape(m) for m in re.findall(r'"((?:[^"\\]|\\.)*)"', region)]
    assert len(literals) % 2 == 0
    return list(zip(literals[::2], literals[1::2]))


def strip(text):
    while text.endswith('...'):
        text = text[:-3]
    return text.rstrip('…')


class Old:
    """The two-step lookup of the old i18n.rs."""

    def __init__(self, pairs, english_keyed):
        self.pairs = pairs
        self.english_keyed = english_keyed

    def english(self, text):
        text = strip(text)
        for pt, en in self.pairs:
            if pt.rstrip('…') == text:
                return en.rstrip('…')
        if text.startswith('Exportar '):
            rest = text[len('Exportar '):]
            return 'Export ' + rest.replace('Qld', 'Qlt').replace('sem perdas', 'lossless')
        if text.startswith('Recorte salvo: '):
            return 'Selection saved: ' + text[len('Recorte salvo: '):]
        if text.startswith('Zoom manual'):
            return 'Manual zoom' + text[len('Zoom manual'):]
        return text.replace(' · JPEG sem perdas · proporção ', ' · lossless JPEG · aspect ratio ')

    def t(self, text, language):
        value = self.english(text)
        if language == 'en':
            return value
        index = ('es', 'fr', 'it').index(language)

        def translate(key):
            entry = self.english_keyed.get(key)
            return entry[index] if entry else None

        if translate(value) is not None:
            return translate(value)
        if value.startswith('Export '):
            rest = value[len('Export '):]
            return translate('Export') + ' ' + rest.replace('Qlt', translate('Qlt')).replace(
                'lossless', translate('lossless'))
        if value.startswith('Selection saved: '):
            return translate('Selection saved') + ': ' + value[len('Selection saved: '):]
        if value.startswith('Manual zoom'):
            return translate('Manual zoom') + value[len('Manual zoom'):]
        return value.replace(' · lossless JPEG · aspect ratio ', {
            'es': ' · JPEG sin pérdidas · proporción ',
            'fr': ' · JPEG sans perte · rapport ',
            'it': ' · JPEG senza perdita · proporzioni ',
        }[language])


def new_t(table, text, language):
    """The lookup of src/i18n/mod.rs: the table, then the templates."""
    text = strip(text)
    if text in table:
        return table[text][language]

    def part(key):
        return table[key][language]

    if text.startswith('Exportar '):
        rest = text[len('Exportar '):]
        return part('Exportar') + ' ' + rest.replace('Qld', part('Qld')).replace('sem perdas', part('sem perdas'))
    if text.startswith('Recorte salvo: '):
        return part('Recorte salvo') + ': ' + text[len('Recorte salvo: '):]
    if text.startswith('Zoom manual'):
        return part('Zoom manual') + text[len('Zoom manual'):]
    return text.replace(' · JPEG sem perdas · proporção ', ' · ' + part('JPEG sem perdas · proporção') + ' ')


def main():
    pairs = pairs_of(open('src/i18n.rs', encoding='utf-8').read())
    old = Old(pairs, json.load(open('src/translations.json', encoding='utf-8')))
    golden = json.load(open('tests/fixtures/i18n_golden.json', encoding='utf-8'))
    table = {}
    for pt, _ in pairs:
        key = pt.rstrip('…')
        if key not in table:
            table[key] = {language: old.t(key, language) for language in LANGUAGES}
    # Parts of the templates: the English side as english() wrote it, the others as the
    # English-keyed table translated it.
    parts = {
        'Exportar': ('Export', 'Export'),
        'Qld': ('Qlt', 'Qlt'),
        'sem perdas': ('lossless', 'lossless'),
        'Recorte salvo': ('Selection saved', 'Selection saved'),
        'Zoom manual': ('Manual zoom', 'Manual zoom'),
    }
    for key, (english, english_key) in parts.items():
        entry = {'en': english}
        for index, language in enumerate(('es', 'fr', 'it')):
            entry[language] = old.english_keyed[english_key][index]
        assert table.get(key, entry) == entry, key
        table[key] = entry
    table['JPEG sem perdas · proporção'] = {
        'en': 'lossless JPEG · aspect ratio',
        'es': 'JPEG sin pérdidas · proporción',
        'fr': 'JPEG sans perte · rapport',
        'it': 'JPEG senza perdita · proporzioni',
    }
    # Sources without an english() pair that the English-keyed table still translated, because
    # the Portuguese text equals one of its English keys.
    added = []
    for source, expected in golden.items():
        key = strip(source)
        if key in table:
            continue
        if any(new_t(table, source, language) != expected[language] for language in LANGUAGES):
            table[key] = {language: old.t(key, language) for language in LANGUAGES}
            added.append(key)
    for source, expected in golden.items():
        for language in LANGUAGES:
            assert old.t(source, language) == expected[language], (source, language)
            assert new_t(table, source, language) == expected[language], (source, language)
    print(f'{len(pairs)} pairs, {len(table)} entries; added from the English keys: {added}', file=sys.stderr)
    with open('src/i18n/translations.json', 'w', encoding='utf-8') as out:
        json.dump(table, out, ensure_ascii=False, indent=2, sort_keys=True)
        out.write('\n')


main()
