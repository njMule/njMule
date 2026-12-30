// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

// Pure batch file renaming logic with prefix/suffix, find/replace (plain text or regex),
// sequential numbering, separator cleanup, case transforms, and collision detection.

export type CaseMode = 'unchanged' | 'lower' | 'upper' | 'title';
export type NumberPosition = 'none' | 'prefix' | 'suffix';

export interface MassRenameOptions {
    find: string;
    replace: string;
    useRegex: boolean;
    caseInsensitive: boolean;
    prefix: string;
    suffix: string;
    cleanSeparators: boolean;
    caseMode: CaseMode;
    numberPosition: NumberPosition;
    numberStart: number;
    numberStep: number;
    numberPad: number;
    numberSeparator: string;
}

export interface RenameItem {
    hash: string;
    name: string;
}

export interface RenamePreview {
    hash: string;
    before: string;
    after: string;
    changed: boolean;
    collision: boolean;
}

export interface MassRenamePlan {
    rows: RenamePreview[];
    error: string | null;
    hasCollisions: boolean;
    changedCount: number;
}

export function defaultMassRenameOptions(): MassRenameOptions {
    return {
        find: '',
        replace: '',
        useRegex: false,
        caseInsensitive: true,
        prefix: '',
        suffix: '',
        cleanSeparators: false,
        caseMode: 'unchanged',
        numberPosition: 'none',
        numberStart: 1,
        numberStep: 1,
        numberPad: 2,
        numberSeparator: ' - ',
    };
}

function splitName(fileName: string): { stem: string; ext: string } {
    const dot = fileName.lastIndexOf('.');
    if (dot > 0 && fileName.length - dot <= 12) {
        return { stem: fileName.slice(0, dot), ext: fileName.slice(dot) };
    }
    return { stem: fileName, ext: '' };
}

function toTitleCase(text: string): string {
    return text.replace(/\p{L}+/gu, (word) => word[0]!.toUpperCase() + word.slice(1).toLowerCase());
}

function escapeRegex(text: string): string {
    return text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

function sanitizeFileName(name: string): string {
    return name
        .replace(/[\\/:*?"<>|]/g, '_')
        .replace(/\s{2,}/g, ' ')
        .trim();
}

export function buildMassRenamePlan(items: RenameItem[], options: MassRenameOptions): MassRenamePlan {
    let matcher: RegExp | null = null;
    if (options.find !== '') {
        try {
            const pattern = options.useRegex ? options.find : escapeRegex(options.find);
            const flags = options.caseInsensitive ? 'gi' : 'g';
            matcher = new RegExp(pattern, flags);
        } catch (e) {
            return {
                rows: items.map((i) => ({
                    hash: i.hash,
                    before: i.name,
                    after: i.name,
                    changed: false,
                    collision: false,
                })),
                error: e instanceof Error ? e.message : String(e),
                hasCollisions: false,
                changedCount: 0,
            };
        }
    }

    const start = Number.isFinite(options.numberStart) ? Math.trunc(options.numberStart) : 1;
    const step = Number.isFinite(options.numberStep) && options.numberStep !== 0 ? Math.trunc(options.numberStep) : 1;
    const pad = Math.max(1, Math.min(8, Math.trunc(options.numberPad || 1)));

    const provisional = items.map((item, idx) => {
        const { stem: rawStem, ext } = splitName(item.name);
        let stem = rawStem;
        if (options.cleanSeparators) {
            stem = stem
                .replace(/[._]+/g, ' ')
                .replace(/\s{2,}/g, ' ')
                .trim();
        }
        if (matcher !== null) {
            stem = stem.replace(matcher, options.replace);
        }
        switch (options.caseMode) {
            case 'lower':
                stem = stem.toLowerCase();
                break;
            case 'upper':
                stem = stem.toUpperCase();
                break;
            case 'title':
                stem = toTitleCase(stem);
                break;
            default:
                break;
        }
        stem = `${options.prefix}${stem}${options.suffix}`;
        if (options.numberPosition !== 'none') {
            const num = String(start + idx * step).padStart(pad, '0');
            stem =
                options.numberPosition === 'prefix'
                    ? `${num}${options.numberSeparator}${stem}`
                    : `${stem}${options.numberSeparator}${num}`;
        }
        const safeStem = sanitizeFileName(stem);
        const after = safeStem === '' ? item.name : `${safeStem}${ext}`;
        return {
            hash: item.hash,
            before: item.name,
            after,
            changed: after !== item.name,
            collision: false,
        };
    });

    const counts = new Map<string, number>();
    for (const row of provisional) {
        const key = row.after.toLowerCase();
        counts.set(key, (counts.get(key) ?? 0) + 1);
    }
    let hasCollisions = false;
    let changedCount = 0;
    for (const row of provisional) {
        if ((counts.get(row.after.toLowerCase()) ?? 0) > 1) {
            row.collision = true;
            hasCollisions = true;
        }
        if (row.changed) {
            changedCount += 1;
        }
    }

    return { rows: provisional, error: null, hasCollisions, changedCount };
}
