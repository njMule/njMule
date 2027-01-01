// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { describe, expect, it } from 'vitest';
import { LANGUAGES } from '../i18n';

const BUNDLES = import.meta.glob<string>('../../i18n/*.properties', { query: '?raw', import: 'default', eager: true });
const SOURCES = import.meta.glob<string>(['../**/*.{ts,vue}', '!../__tests__/**'], {
    query: '?raw',
    import: 'default',
    eager: true,
});
const TRANSLATIONS = LANGUAGES.filter((tag) => tag !== 'en');

type Text = [key: string, text: string];

describe('the translations', () => {
    let texts: Text[] = [];
    let english = new Map<string, string>();
    let wrong: string[] = [];

    it.each(LANGUAGES)('should write every text on a line of its own in %s', (tag) => {
        givenTheTextsOf(tag);
        whenTheLinesThatAreNoTextAreSought(tag);
        thenNothingIsWrong();
    });

    it.each(LANGUAGES)('should give each text once in %s', (tag) => {
        givenTheTextsOf(tag);
        whenTheKeysGivenTwiceAreSought();
        thenNothingIsWrong();
    });

    it.each(LANGUAGES)('should leave no text blank in %s', (tag) => {
        givenTheTextsOf(tag);
        whenTheBlankTextsAreSought();
        thenNothingIsWrong();
    });

    it.each(TRANSLATIONS)('should translate every text of njMule in %s', (tag) => {
        givenTheTextsOf(tag);
        givenTheEnglishTexts();
        whenTheTextsLeftInEnglishAreSought();
        thenNothingIsWrong();
    });

    it.each(TRANSLATIONS)('should hold no text that English lacks in %s', (tag) => {
        givenTheTextsOf(tag);
        givenTheEnglishTexts();
        whenTheTextsUnknownToEnglishAreSought();
        thenNothingIsWrong();
    });

    it.each(TRANSLATIONS)('should keep the placeholders of the English texts in %s', (tag) => {
        givenTheTextsOf(tag);
        givenTheEnglishTexts();
        whenTheTextsWithOtherPlaceholdersAreSought();
        thenNothingIsWrong();
    });

    it('should have every text the interface names', () => {
        givenTheEnglishTexts();
        whenTheTextsNamedButUnknownAreSought();
        thenNothingIsWrong();
    });

    function givenTheTextsOf(tag: string): void {
        texts = textsOf(bundle(tag));
    }

    // Those a translation may reword, IDS_*, with njMule's own.
    function givenTheEnglishTexts(): void {
        english = new Map([...textsOf('emule.properties'), ...textsOf('nj.properties')]);
    }

    function whenTheLinesThatAreNoTextAreSought(tag: string): void {
        wrong = linesOf(bundle(tag)).filter((line) => textOf(line) === null);
    }

    function whenTheKeysGivenTwiceAreSought(): void {
        const keys = texts.map(([key]) => key);
        wrong = keys.filter((key, i) => keys.indexOf(key) !== i);
    }

    function whenTheBlankTextsAreSought(): void {
        wrong = texts.filter(([, text]) => text.trim() === '').map(([key]) => key);
    }

    function whenTheTextsLeftInEnglishAreSought(): void {
        const translated = new Set(texts.map(([key]) => key));
        wrong = [...english.keys()].filter((key) => key.startsWith('nj.') && !translated.has(key));
    }

    function whenTheTextsUnknownToEnglishAreSought(): void {
        wrong = texts.filter(([key]) => !english.has(key)).map(([key]) => key);
    }

    function whenTheTextsWithOtherPlaceholdersAreSought(): void {
        wrong = texts
            .filter(([key, text]) => english.has(key) && placeholders(text) !== placeholders(english.get(key)!))
            .map(([key, text]) => `${key}=${text}`);
    }

    function whenTheTextsNamedButUnknownAreSought(): void {
        wrong = Object.entries(SOURCES).flatMap(([file, source]) =>
            [...source.matchAll(/['"`]((?:nj\.[\w.]*\w)|IDS_[A-Z0-9_]+)['"`]/g)]
                .map((named) => named[1]!)
                .filter((key) => !english.has(key))
                .map((key) => `${file}: ${key}`),
        );
    }

    function thenNothingIsWrong(): void {
        expect(wrong).toEqual([]);
    }
});

// njMule's own texts of a language, pt-BR in nj_pt_BR.properties.
function bundle(tag: string): string {
    return tag === 'en' ? 'nj.properties' : `nj_${tag.replace('-', '_')}.properties`;
}

// The lines of a bundle, comments and blank lines aside.
function linesOf(name: string): string[] {
    return (BUNDLES[`../../i18n/${name}`] ?? '').split('\n').filter((line) => line !== '' && !line.startsWith('#'));
}

function textOf(line: string): Text | null {
    const parts = /^(nj\.[A-Za-z0-9_.]+|IDS_[A-Z0-9_]+)=(.*)$/.exec(line);
    return parts === null ? null : [parts[1]!, parts[2]!];
}

function textsOf(name: string): Text[] {
    return linesOf(name)
        .map(textOf)
        .filter((text) => text !== null);
}

// What each argument is written as, whatever the order they stand in: "%2$s of %1$d" is "1d 2s".
function placeholders(text: string): string {
    let next = 1;
    return [...text.matchAll(/%(?:(\d+)\$)?(\.\d+)?([sdfcx%])/g)]
        .map(([, position, precision = '', kind]) => (kind === '%' ? '%' : `${position ?? next++}${precision}${kind}`))
        .sort()
        .join(' ');
}
