// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { describe, expect, it } from 'vitest';
import { buildMassRenamePlan, defaultMassRenameOptions } from '../mass-rename';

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
