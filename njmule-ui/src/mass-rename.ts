// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

// Pure batch file renaming logic with synchronised editing of all names, prefix/suffix, find/replace (plain text or
// regex), sequential numbering, separator cleanup, case transforms, and collision detection.

export type CaseMode = 'unchanged' | 'lower' | 'upper' | 'title';
export type NumberPosition = 'none' | 'prefix' | 'suffix';
/** Whether the columns of the names are counted from their start or from their end, before the extension. */
export type Align = 'start' | 'end';

/** What stands in the mask for characters that are not the same in every name. */
export const DIFFERENT = '·';

export interface MassRenameOptions {
    find: string;
    replace: string;
    useRegex: boolean;
    caseInsensitive: boolean;
    prefix: string;
    suffix: string;
    cleanSeparators: boolean;
    /** Characters taken out of the names. */
    removeChars: string;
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
    /** Where the file is: names may be the same in different folders. */
    path?: string;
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
        removeChars: '',
        caseMode: 'unchanged',
        numberPosition: 'none',
        numberStart: 1,
        numberStep: 1,
        numberPad: 2,
        numberSeparator: ' - ',
    };
}

/** The names without their extensions, which stay as they are. */
export function stemsOf(items: RenameItem[]): string[] {
    return items.map((item) => splitName(item.name).stem);
}

/** One line for all the names: each character they have in common at its place, {@link DIFFERENT} for the others. */
export function maskOf(stems: string[], align: Align): string {
    const columns = stems.map((stem) => inOrder([...stem], align));
    const longest = Math.max(0, ...columns.map((column) => column.length));
    const mask = Array.from({ length: longest }, (_, at) => {
        const first = columns[0]?.[at];
        return first !== undefined && columns.every((column) => column[at] === first) ? first : DIFFERENT;
    });
    return inOrder(mask, align).join('');
}

/** Does to every name what was done to the mask: the characters typed and deleted, at the same place. */
export function editTogether(stems: string[], before: string, after: string, align: Align): string[] {
    const [old, now] = [[...before], [...after]];
    let start = 0;
    while (start < old.length && start < now.length && old[start] === now[start]) {
        start += 1;
    }
    let end = 0;
    while (end < old.length - start && end < now.length - start && old.at(-1 - end) === now.at(-1 - end)) {
        end += 1;
    }
    const typed = now.slice(start, now.length - end).join('');
    return stems.map((stem) => replaceAt(stem, old.length, start, old.length - end, typed, align));
}

/** Puts each line into the name of the same row at {@code column} of the mask; names without a line stay. */
export function insertColumn(stems: string[], lines: string[], mask: string, column: number, align: Align): string[] {
    const length = [...mask].length;
    return stems.map((stem, row) => replaceAt(stem, length, column, column, lines[row] ?? '', align));
}

// Replaces the columns from {@code start} to {@code end} of a mask of {@code length} in one name.
function replaceAt(stem: string, length: number, start: number, end: number, text: string, align: Align): string {
    const characters = [...stem];
    // Counted from the end, the columns a shorter name lacks are the first ones.
    const shift = align === 'end' ? characters.length - length : 0;
    const from = Math.min(Math.max(0, start + shift), characters.length);
    const to = Math.min(Math.max(from, end + shift), characters.length);
    return [...characters.slice(0, from), text, ...characters.slice(to)].join('');
}

function inOrder(characters: string[], align: Align): string[] {
    return align === 'end' ? characters.reverse() : characters;
}

function folderOf(path: string | undefined): string {
    return path === undefined ? '' : path.slice(0, Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\')) + 1);
}

// Two files cannot have the same name in the same folder, whatever the case on most systems.
function placeOf(path: string | undefined, name: string): string {
    return folderOf(path) + name.toLowerCase();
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

/**
 * The names the files get: from {@code stems}, their names as edited together, by the rules of {@code options}. The
 * {@code others} are the files not chosen, whose names stay.
 */
export function buildMassRenamePlan(
    items: RenameItem[],
    options: MassRenameOptions,
    stems: string[] = stemsOf(items),
    others: RenameItem[] = [],
): MassRenamePlan {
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
        const { ext } = splitName(item.name);
        let stem = stems[idx] ?? '';
        if (options.cleanSeparators) {
            stem = stem
                .replace(/[._]+/g, ' ')
                .replace(/\s{2,}/g, ' ')
                .trim();
        }
        if (options.removeChars !== '') {
            const removed = new Set(options.removeChars);
            stem = [...stem].filter((character) => !removed.has(character)).join('');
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

    const places = provisional.map((row, idx) => placeOf(items[idx]?.path, row.after));
    const taken = new Set(others.map((other) => placeOf(other.path, other.name)));
    const counts = new Map<string, number>();
    for (const place of places) {
        counts.set(place, (counts.get(place) ?? 0) + 1);
    }
    let hasCollisions = false;
    let changedCount = 0;
    for (const [idx, row] of provisional.entries()) {
        const place = places[idx] ?? '';
        // A name that stays was there before: only a new one is in the way.
        if ((counts.get(place) ?? 0) > 1 || (row.changed && taken.has(place))) {
            row.collision = true;
            hasCollisions = true;
        }
        if (row.changed) {
            changedCount += 1;
        }
    }

    return { rows: provisional, error: null, hasCollisions, changedCount };
}
