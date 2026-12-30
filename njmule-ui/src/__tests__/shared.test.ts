// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { beforeEach, describe, expect, it } from 'vitest';
import {
    fileKind,
    hashingText,
    holds,
    mayHoldPersonalFiles,
    placeKey,
    places,
    shownPlaces,
    treeMove,
    type FileKind,
    type Place,
    type TreeMove,
} from '../shared';

describe('the places of the shared files', () => {
    const files = ['D:\\Shared\\Books\\a.epub', 'D:\\Shared\\Films\\b.mkv', 'D:\\Shared\\c.iso', 'E:\\Music\\d.mp3'];
    let tree: Place[] = [];

    it('should list all files, the incoming folder, then each shared folder', () => {
        whenTheTreeIsMade([{ path: 'D:\\Shared', subdirectories: true }], 'C:\\Incoming');
        thenTheTopPlacesAre(['all', 'incoming', 'folder']);
    });

    it('should show the subfolders that hold files under a folder shared with them', () => {
        whenTheTreeIsMade([{ path: 'D:\\Shared', subdirectories: true }], 'C:\\Incoming');
        thenTheSubfoldersAre(['D:\\Shared\\Books', 'D:\\Shared\\Films']);
    });

    it('should show no subfolder under a folder shared alone', () => {
        whenTheTreeIsMade([{ path: 'D:\\Shared', subdirectories: false }], 'C:\\Incoming');
        thenTheSubfoldersAre([]);
    });

    it('should not list the incoming folder twice when it is shared too', () => {
        whenTheTreeIsMade([{ path: 'C:\\Incoming', subdirectories: false }], 'C:\\Incoming');
        thenTheTopPlacesAre(['all', 'incoming']);
    });

    it('should count files for every place and subfolder in one pass', () => {
        whenTheTreeIsMade(
            [
                { path: 'D:\\Shared', subdirectories: true },
                { path: 'E:\\Music', subdirectories: false },
            ],
            'C:\\Incoming',
        );
        thenTheCountsAre([4, 0, 3, 1], [1, 1]);
    });

    it('should list individual files right after incoming only when there are some', () => {
        tree = places([{ path: 'D:\\Shared', subdirectories: true }], 'C:\\Incoming', files, 2);
        thenTheTopPlacesAre(['all', 'incoming', 'individual', 'folder']);
        expect(tree[2]?.count).toBe(2);
    });

    it('should keep folders collapsed until opened', () => {
        whenTheTreeIsMade([{ path: 'D:\\Shared', subdirectories: true }], 'C:\\Incoming');
        expect(shownPlaces(tree, new Set()).map((p) => p.kind)).toEqual(['all', 'incoming', 'folder']);
        expect(shownPlaces(tree, new Set([placeKey(tree[2]!)])).map((p) => p.kind)).toEqual([
            'all',
            'incoming',
            'folder',
            'subfolder',
            'subfolder',
        ]);
    });

    function whenTheTreeIsMade(directories: { path: string; subdirectories: boolean }[], incoming: string): void {
        tree = places(directories, incoming, files);
    }

    function thenTheTopPlacesAre(kinds: string[]): void {
        expect(tree.map((p) => p.kind)).toEqual(kinds);
    }

    function thenTheSubfoldersAre(paths: string[]): void {
        expect(tree[2]?.children.map((c) => c.path) ?? []).toEqual(paths);
    }

    function thenTheCountsAre(topCounts: number[], childCounts: number[]): void {
        expect(tree.map((p) => p.count)).toEqual(topCounts);
        expect(tree[2]?.children.map((c) => c.count) ?? []).toEqual(childCounts);
    }
});

describe('a place', () => {
    let held: boolean | undefined;

    it('should hold the files below a folder shared with its subfolders', () => {
        whenAsked({ kind: 'folder', path: 'D:\\Shared', subdirectories: true }, 'D:\\Shared\\Books\\a.epub');
        thenItHoldsIt(true);
    });

    it('should hold only its own files when shared alone', () => {
        whenAsked({ kind: 'folder', path: 'D:\\Shared', subdirectories: false }, 'D:\\Shared\\Books\\a.epub');
        thenItHoldsIt(false);
    });

    it('should not take a folder whose name only starts the same', () => {
        whenAsked({ kind: 'subfolder', path: '/srv/share', subdirectories: true }, '/srv/shared/x.iso');
        thenItHoldsIt(false);
    });

    it('should hold only individually shared files under the individual place', () => {
        expect(holds({ kind: 'individual', path: '', subdirectories: false }, 'C:\\Users\\ann\\note.pdf', true)).toBe(
            true,
        );
        expect(holds({ kind: 'individual', path: '', subdirectories: false }, 'D:\\Shared\\c.iso', false)).toBe(false);
    });

    function whenAsked(place: Pick<Place, 'kind' | 'path' | 'subdirectories'>, file: string): void {
        held = holds(place, file);
    }

    function thenItHoldsIt(expected: boolean): void {
        expect(held).toBe(expected);
    }
});

describe('the keys of the tree', () => {
    const tree = places(
        [
            { path: 'D:\\Shared', subdirectories: true },
            { path: 'E:\\Music', subdirectories: false },
        ],
        'C:\\Incoming',
        ['D:\\Shared\\Books\\a.epub', 'D:\\Shared\\Films\\b.mkv'],
    );
    const shared = tree[2]!;
    const books = shared.children[0]!;
    let opened: Set<string> = new Set();
    let move: TreeMove | null = null;

    beforeEach(() => {
        opened = new Set();
        move = null;
    });

    it('should move the choice down to the next place in sight', () => {
        whenPressed('ArrowDown', tree[1]!);
        thenItChooses(shared);
    });

    it('should go over the subfolders of a closed folder', () => {
        whenPressed('ArrowDown', shared);
        thenItChooses(tree[3]!);
    });

    it('should open a closed folder towards the end', () => {
        whenPressed('ArrowRight', shared);
        thenItToggles(shared);
    });

    it('should go into an open folder towards the end', () => {
        givenOpened(shared);
        whenPressed('ArrowRight', shared);
        thenItChooses(books);
    });

    it('should close an open folder towards the start', () => {
        givenOpened(shared);
        whenPressed('ArrowLeft', shared);
        thenItToggles(shared);
    });

    it('should go from a subfolder to its folder towards the start', () => {
        givenOpened(shared);
        whenPressed('ArrowLeft', books);
        thenItChooses(shared);
    });

    it('should take the end as the left in a right-to-left layout', () => {
        givenOpened(shared);
        whenPressed('ArrowLeft', shared, true);
        thenItChooses(books);
    });

    it('should leave the other keys to the page', () => {
        whenPressed('Enter', shared);
        thenNothingMoves();
    });

    function givenOpened(place: Place): void {
        opened = new Set([placeKey(place)]);
    }

    function whenPressed(key: string, at: Place, rtl = false): void {
        move = treeMove(key, tree, opened, at, rtl);
    }

    function thenItChooses(place: Place): void {
        expect(move?.choose?.path).toBe(place.path);
    }

    function thenItToggles(place: Place): void {
        expect(move?.toggle?.path).toBe(place.path);
        expect(move?.choose).toBeUndefined();
    }

    function thenNothingMoves(): void {
        expect(move).toBeNull();
    }
});

describe('a folder to share', () => {
    let warned: boolean | undefined;

    it.each([
        'C:\\',
        'D:',
        '\\\\nas\\films',
        'C:\\Windows\\Fonts',
        'C:\\Program Files (x86)\\Game',
        'C:\\Users',
        'C:\\Users\\ann',
        'C:\\Users\\ann\\Documents\\Books',
        'C:\\Users\\ann\\AppData\\Roaming',
        'C:\\Users\\ann\\OneDrive\\Pictures',
        '/',
        '/etc',
        '/usr/share/doc',
        '/home',
        '/home/ann',
        '/home/ann/.ssh',
        '/Users/ann/Desktop',
        '/root',
    ])('should be asked about first when it is %s', (path) => {
        whenChecked(path);
        thenItIsWarnedAbout(true);
    });

    it.each([
        'D:\\Shared',
        'C:\\Users\\ann\\Videos',
        'C:\\Users\\Public\\Music',
        '\\\\nas\\films\\new',
        '/srv/share',
        '/home/ann/Downloads',
        '/Users/Shared/Films',
    ])('should be shared at once when it is %s', (path) => {
        whenChecked(path);
        thenItIsWarnedAbout(false);
    });

    function whenChecked(path: string): void {
        warned = mayHoldPersonalFiles(path);
    }

    function thenItIsWarnedAbout(expected: boolean): void {
        expect(warned).toBe(expected);
    }
});

describe('the kind of a shared file', () => {
    let kind: FileKind | undefined;

    it.each([
        ['film.m2ts', 'video'],
        ['song.MIDI', 'audio'],
        ['logo.psd', 'image'],
        ['notes.nfo', 'document'],
        ['backup.cab', 'archive'],
        ['disc.mds', 'disc_image'],
        ['setup.bat', 'program'],
        ['comic.cbz', 'other'],
        ['README', 'other'],
    ])('should tell that %s holds %s, as the engine does', (name, expected) => {
        whenItsKindIsTold(name);
        thenTheKindIs(expected as FileKind);
    });

    function whenItsKindIsTold(name: string): void {
        kind = fileKind(name);
    }

    function thenTheKindIs(expected: FileKind): void {
        expect(kind).toBe(expected);
    }
});

describe('the hashing status text', () => {
    const translate = (key: string, ...args: unknown[]) => [key, ...args].join(':');
    let text = '';

    it('should be empty while nothing is hashing', () => {
        whenFormatting(undefined);
        thenTheTextIs('');
    });

    it('should name the single file being hashed', () => {
        whenFormatting({ file: 'film.mkv', remaining: 1 });
        thenTheTextIs('nj.shared.hashingOne:film.mkv');
    });

    it('should name the file and remaining count when more files wait', () => {
        whenFormatting({ file: 'film.mkv', remaining: 4 });
        thenTheTextIs('nj.shared.hashing:film.mkv:4');
    });

    it('should show the count before the first file name arrives', () => {
        whenFormatting({ remaining: 3 });
        thenTheTextIs('nj.shared.hashingCount:3');
    });

    function whenFormatting(hashing: { file?: string; remaining: number } | undefined): void {
        text = hashingText(hashing, translate);
    }

    function thenTheTextIs(expected: string): void {
        expect(text).toBe(expected);
    }
});
