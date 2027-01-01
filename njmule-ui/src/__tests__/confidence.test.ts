// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { describe, expect, it } from 'vitest';
import {
    CONFIDENCE_META,
    confidenceRank,
    confidenceReasonsText,
    hasConfidenceBadge,
    isFlagged,
    verdictWarning,
} from '../confidence';

describe('confidence helpers', () => {
    it('should warn only of a shared file that holds something else than its name tells', () => {
        const told = (['matches', 'unknown', 'mislabelled', 'fake'] as const).map((v) => verdictWarning(v, (k) => k));
        expect(told).toEqual([null, null, 'nj.confidence.container.mislabelled', 'nj.confidence.container.fake']);
    });

    it('flags only suspicious, likely_fake, fake and spam bands', () => {
        expect(isFlagged(undefined)).toBe(false);
        expect(isFlagged('genuine')).toBe(false);
        expect(isFlagged('clean')).toBe(false);
        expect(isFlagged('suspicious')).toBe(true);
        expect(isFlagged('likely_fake')).toBe(true);
        expect(isFlagged('fake')).toBe(true);
        expect(isFlagged('spam')).toBe(true);
    });

    it('shows badges for genuine and flagged levels, staying quiet on plain clean rows', () => {
        expect(hasConfidenceBadge('genuine')).toBe(true);
        expect(hasConfidenceBadge('clean')).toBe(false);
        expect(hasConfidenceBadge(undefined)).toBe(false);
        expect(hasConfidenceBadge('suspicious')).toBe(true);
        expect(hasConfidenceBadge('fake')).toBe(true);
    });

    it('orders confidence from genuine to spam', () => {
        expect(confidenceRank('genuine')).toBeLessThan(confidenceRank('clean'));
        expect(confidenceRank('clean')).toBeLessThan(confidenceRank('suspicious'));
        expect(confidenceRank('suspicious')).toBeLessThan(confidenceRank('likely_fake'));
        expect(confidenceRank('likely_fake')).toBeLessThan(confidenceRank('fake'));
        expect(confidenceRank('fake')).toBeLessThan(confidenceRank('spam'));
    });

    it('formats explanatory tooltip lines with translated reasons, seen-before note and container verdict', () => {
        const text = confidenceReasonsText(
            'fake',
            ['double_extension', 'seen_under_other_names'],
            'matches',
            true,
            (key) => `[${key}]`,
        );
        expect(text).toContain(`[${CONFIDENCE_META.fake.key}]`);
        expect(text).toContain('[nj.confidence.seenBefore]');
        expect(text).toContain('[nj.confidence.reason.double_extension]');
        expect(text).toContain('[nj.confidence.reason.seen_under_other_names]');
        expect(text).toContain('[nj.confidence.container.matches]');
    });

    it('avoids duplicating container verdict when already listed in reasons', () => {
        const text = confidenceReasonsText('fake', ['container_fake'], 'fake', false, (key) => key);
        expect(text.split('\n')).toHaveLength(2);
    });
});
