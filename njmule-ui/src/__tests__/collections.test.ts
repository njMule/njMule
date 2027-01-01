// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { beforeEach, describe, expect, it } from 'vitest';
import { collectionGiven, collectionOpen, isCollection, openCollections } from '../collections';

describe('the collections opened from outside', () => {
    beforeEach(() => {
        while (collectionOpen.value) {
            collectionOpen.value = false;
        }
    });

    it('should know a collection by its name', () => {
        const named = ['C:\\music\\Songs.eMuleCollection', 'songs.emulecollection', 'ed2k://|file|a', 'songs.txt'].map(
            isCollection,
        );
        expect(named).toEqual([true, true, false, false]);
    });

    it('should show the next collection once one is closed', () => {
        givenCollections('a.emulecollection', 'b.emulecollection');
        whenTheOneShownIsClosed();
        thenItShows('b.emulecollection');
    });

    it('should show a collection given twice once', () => {
        givenCollections('a.emulecollection', 'a.emulecollection');
        givenCollections('a.emulecollection');
        whenTheOneShownIsClosed();
        thenNoneShows();
    });

    function givenCollections(...all: string[]): void {
        openCollections(all);
    }

    function whenTheOneShownIsClosed(): void {
        collectionOpen.value = false;
    }

    function thenItShows(expected: string): void {
        expect(collectionOpen.value).toBe(true);
        expect(collectionGiven.value).toBe(expected);
    }

    function thenNoneShows(): void {
        expect(collectionOpen.value).toBe(false);
        expect(collectionGiven.value).toBeNull();
    }
});
