// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import type { Schemas } from './api/client';
import type { IconName } from './icons';
import type { Tone } from './transfers';

// Warning-only file confidence presentation (icon + label + explanatory tooltip, never colour alone).

export type Confidence = NonNullable<Schemas['SearchResult']['confidence']>;
export type ContainerVerdict = NonNullable<Schemas['Download']['containerVerdict']>;

export const CONFIDENCE_ORDER: readonly Confidence[] = [
    'genuine',
    'clean',
    'suspicious',
    'likely_fake',
    'fake',
    'spam',
];

export const CONFIDENCE_META: Record<Confidence, { key: string; icon: IconName; tone: Tone }> = {
    genuine: { key: 'nj.confidence.genuine', icon: 'CHECK_CIRCLE', tone: 'success' },
    clean: { key: 'nj.confidence.clean', icon: 'SHIELD', tone: 'neutral' },
    suspicious: { key: 'nj.confidence.suspicious', icon: 'WARNING', tone: 'warning' },
    likely_fake: { key: 'nj.confidence.likely_fake', icon: 'WARNING', tone: 'warning' },
    fake: { key: 'nj.confidence.fake', icon: 'ERROR', tone: 'danger' },
    spam: { key: 'nj.confidence.spam', icon: 'SPAM', tone: 'warning' },
};

const REASON_KEYS: Record<string, string> = {
    double_extension: 'nj.confidence.reason.double_extension',
    container_fake: 'nj.confidence.reason.container_fake',
    container_mislabelled: 'nj.confidence.reason.container_mislabelled',
    conflicting_names: 'nj.confidence.reason.conflicting_names',
    seen_under_other_names: 'nj.confidence.reason.seen_under_other_names',
    duration_bitrate_mismatch: 'nj.confidence.reason.duration_bitrate_mismatch',
    tiny_video: 'nj.confidence.reason.tiny_video',
    multiple_aich: 'nj.confidence.reason.multiple_aich',
    spam_rated: 'nj.confidence.reason.spam_rated',
    negative_ratings: 'nj.confidence.reason.negative_ratings',
    custom_filter_rule: 'nj.confidence.reason.custom_filter_rule',
};

const VERDICT_KEYS: Partial<Record<ContainerVerdict, string>> = {
    matches: 'nj.confidence.container.matches',
    mislabelled: 'nj.confidence.container.mislabelled',
    fake: 'nj.confidence.container.fake',
};

/** What to tell of a file that holds something else than its name tells; null for any other. */
export function verdictWarning(verdict: ContainerVerdict, translate: (key: string) => string): string | null {
    const key = verdict === 'fake' || verdict === 'mislabelled' ? VERDICT_KEYS[verdict] : undefined;
    return key === undefined ? null : translate(key);
}

/** Whether a confidence level represents a warning that should be highlighted. */
export function isFlagged(confidence: Confidence | undefined): boolean {
    return (
        confidence === 'suspicious' || confidence === 'likely_fake' || confidence === 'fake' || confidence === 'spam'
    );
}

/** Whether a row should show a confidence chip (warnings and verified-genuine files, avoiding noise on plain clean rows). */
export function hasConfidenceBadge(confidence: Confidence | undefined): boolean {
    return confidence === 'genuine' || isFlagged(confidence);
}

/** Sort rank for confidence levels: highest trust first, fake/spam last. */
export function confidenceRank(confidence: Confidence | undefined): number {
    const idx = CONFIDENCE_ORDER.indexOf(confidence ?? 'clean');
    return idx < 0 ? 1 : idx;
}

/** Human-readable explanation lines for the confidence tooltip and download details banner. */
export function confidenceReasonsText(
    confidence: Confidence | undefined,
    reasons: readonly string[] | undefined,
    verdict: ContainerVerdict | undefined,
    seenBefore: boolean | undefined,
    translate: (key: string) => string,
): string {
    const lines: string[] = [];
    if (confidence !== undefined) {
        lines.push(translate(CONFIDENCE_META[confidence].key));
    }
    if (seenBefore) {
        lines.push(`• ${translate('nj.confidence.seenBefore')}`);
    }
    for (const code of reasons ?? []) {
        const key = REASON_KEYS[code];
        lines.push(`• ${key === undefined ? code : translate(key)}`);
    }
    if (verdict !== undefined && verdict !== 'unknown') {
        const key = VERDICT_KEYS[verdict];
        if (key !== undefined && !(reasons ?? []).includes(`container_${verdict}`)) {
            lines.push(`• ${translate(key)}`);
        }
    }
    return lines.join('\n');
}
