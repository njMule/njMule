// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { describe, expect, it } from 'vitest';
import {
    type Align,
    buildMassRenamePlan,
    defaultMassRenameOptions,
    editTogether,
    insertColumn,
    type MassRenamePlan,
    maskOf,
    type RenameItem,
} from '../mass-rename';

describe('mass-rename', () => {
    const sample = [
        { hash: '1', name: 'show.s01e01.hdtv.mkv' },
        { hash: '2', name: 'show.s01e02.hdtv.mkv' },
    ];

    it('should clean separators, replace text, apply title case and number entries', () => {
        const plan = buildMassRenamePlan(sample, {
            ...defaultMassRenameOptions(),
            cleanSeparators: true,
            find: 'hdtv',
            replace: '1080p',
            caseMode: 'title',
            numberPosition: 'prefix',
            numberStart: 1,
            numberPad: 2,
            numberSeparator: ' - ',
        });
        expect(plan.error).toBeNull();
        expect(plan.hasCollisions).toBe(false);
        expect(plan.changedCount).toBe(2);
        expect(plan.rows[0]?.after).toBe('01 - Show S01E01 1080P.mkv');
        expect(plan.rows[1]?.after).toBe('02 - Show S01E02 1080P.mkv');
    });

    it('should detect name collisions case-insensitively', () => {
        const plan = buildMassRenamePlan(sample, {
            ...defaultMassRenameOptions(),
            useRegex: true,
            find: 's01e0[12]',
            replace: 'episode',
        });
        expect(plan.error).toBeNull();
        expect(plan.hasCollisions).toBe(true);
        expect(plan.rows.every((r) => r.collision)).toBe(true);
    });

    it('should report invalid regular expressions safely', () => {
        const plan = buildMassRenamePlan(sample, {
            ...defaultMassRenameOptions(),
            useRegex: true,
            find: '[unterminated',
        });
        expect(plan.error).not.toBeNull();
        expect(plan.changedCount).toBe(0);
    });
});

describe('the names edited together', () => {
    let stems: string[];
    let align: Align;

    it('should show in the mask the characters all names have at the same place', () => {
        givenTheNames(['show 01 a', 'show 02 b', 'show 10'], 'start');
        thenTheMaskIs('show ····');
    });

    it('should count the places from the end when asked', () => {
        givenTheNames(['one.2024', 'three.2024'], 'end');
        thenTheMaskIs('····e.2024');
    });

    it.each<[Align, string, string, string[]]>([
        // Typed in the middle, deleted, and put in the place of what was selected.
        ['start', 'show ··', 'show S1E··', ['show S1E01', 'show S1E02']],
        ['start', 'show ··', 'sh ··', ['sh 01', 'sh 02']],
        ['start', 'show ··', 'film ··', ['film 01', 'film 02']],
        ['end', 'show ··', 'show ·· HD', ['show 01 HD', 'show 02 HD']],
    ])('should do to every name what is done to the mask (%s, %s to %s)', (from, before, after, expected) => {
        givenTheNames(['show 01', 'show 02'], from);
        whenTheMaskBecomes(before, after);
        thenTheNamesAre(expected);
    });

    it('should type after the end of the names that are shorter', () => {
        givenTheNames(['a', 'long'], 'start');
        whenTheMaskBecomes('····', '····!');
        thenTheNamesAre(['a!', 'long!']);
    });

    it('should count from the end in names of different length', () => {
        givenTheNames(['a.2024', 'long.2024'], 'end');
        whenTheMaskBecomes('····.2024', '···· (2024');
        thenTheNamesAre(['a (2024', 'long (2024']);
    });

    it('should not split characters beyond the basic plane', () => {
        givenTheNames(['🎵 one', '🎵 two'], 'start');
        whenTheMaskBecomes('🎵 ···', '🎵 My ···');
        thenTheNamesAre(['🎵 My one', '🎵 My two']);
    });

    it('should put each line of a column into the name of its row', () => {
        givenTheNames(['ep 01', 'ep 02', 'ep 03'], 'start');
        whenTheColumnIsPutAt(5, [' - Pilot', ' - Return']);
        thenTheNamesAre(['ep 01 - Pilot', 'ep 02 - Return', 'ep 03']);
    });

    function givenTheNames(names: string[], from: Align): void {
        stems = names;
        align = from;
    }

    function whenTheMaskBecomes(before: string, after: string): void {
        stems = editTogether(stems, before, after, align);
    }

    function whenTheColumnIsPutAt(column: number, lines: string[]): void {
        stems = insertColumn(stems, lines, maskOf(stems, align), column, align);
    }

    function thenTheMaskIs(mask: string): void {
        expect(maskOf(stems, align)).toBe(mask);
    }

    function thenTheNamesAre(names: string[]): void {
        expect(stems).toEqual(names);
    }
});

describe('the names in the way', () => {
    let plan: MassRenamePlan;

    it('should tell a new name that another file of the folder has', () => {
        whenRenamed('new.txt', { hash: '1', name: 'old.txt', path: '/a/old.txt' }, [
            { hash: '2', name: 'NEW.txt', path: '/a/NEW.txt' },
        ]);
        thenItIsInTheWay(true);
    });

    it('should take the name of a file of another folder', () => {
        whenRenamed('new.txt', { hash: '1', name: 'old.txt', path: 'C:\\a\\old.txt' }, [
            { hash: '2', name: 'new.txt', path: 'C:\\b\\new.txt' },
        ]);
        thenItIsInTheWay(false);
    });

    it('should leave alone a name that does not change', () => {
        whenRenamed('same.txt', { hash: '1', name: 'same.txt' }, [{ hash: '2', name: 'same.txt' }]);
        thenItIsInTheWay(false);
    });

    function whenRenamed(name: string, item: RenameItem, others: RenameItem[]): void {
        plan = buildMassRenamePlan([item], defaultMassRenameOptions(), [name.replace('.txt', '')], others);
    }

    function thenItIsInTheWay(expected: boolean): void {
        expect(plan.hasCollisions).toBe(expected);
    }
});

describe('the characters to remove', () => {
    it('should go from the name, its extension kept', () => {
        const options = { ...defaultMassRenameOptions(), removeChars: '[]().' };
        const plan = buildMassRenamePlan([{ hash: '1', name: '[Group] film (2024).mkv' }], options);
        expect(plan.rows[0]?.after).toBe('Group film 2024.mkv');
    });
});
