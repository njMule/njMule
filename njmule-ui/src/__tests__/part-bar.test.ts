// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { mount, type VueWrapper } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Schemas } from '../api/client';
import { PART_SIZE } from '../transfers';
import PartBar from '../ui/PartBar.vue';

const WIDTH = 400;
const PARTS = 4;

interface Box {
    x: number;
    y: number;
    width: number;
    height: number;
}

describe('the bar of a download', () => {
    let parts: Schemas['PartMap'];
    let bar: VueWrapper;

    beforeEach(() => {
        parts = { size: PARTS * PART_SIZE, missing: [], requested: [], sources: [] };
        // The test page has no layout: the bar is told its width.
        Object.defineProperty(SVGElement.prototype, 'clientWidth', { configurable: true, value: WIDTH });
        vi.stubGlobal(
            'ResizeObserver',
            class {
                constructor(private readonly resized: () => void) {}
                observe(): void {
                    this.resized();
                }
                disconnect(): void {}
            },
        );
    });

    afterEach(() => {
        bar.unmount();
        Reflect.deleteProperty(SVGElement.prototype, 'clientWidth');
        vi.unstubAllGlobals();
    });

    it('should draw a missing part as high as those on disk when a source has it', async () => {
        givenThePartIsMissing(1, 3);
        await whenTheBarIsDrawn();
        thenTheBoxesAre('available', [{ x: 100, y: 4, width: 100, height: 18 }]);
        thenTheBoxesAre('have', [{ x: 0, y: 4, width: WIDTH, height: 18 }]);
    });

    it('should draw a missing part half as high when no source has it', async () => {
        givenThePartIsMissing(1, 0);
        await whenTheBarIsDrawn();
        thenTheBoxesAre('none', [{ x: 100, y: 13, width: 100, height: 9 }]);
    });

    it('should show a block being requested however small it is', async () => {
        givenABlockIsRequested(2 * PART_SIZE, 1);
        await whenTheBarIsDrawn();
        thenTheBoxesAre('requested', [{ x: 200, y: 4, width: 2, height: 18 }]);
    });

    it('should keep the completed share above the parts', async () => {
        await whenTheBarIsDrawn(PART_SIZE);
        thenTheBoxesAre('done', [{ x: 0, y: 0, width: 100, height: 3 }]);
    });

    function givenThePartIsMissing(part: number, sources: number): void {
        parts.missing = [[part * PART_SIZE, (part + 1) * PART_SIZE]];
        parts.sources = Array.from({ length: PARTS }, (_, i) => (i === part ? sources : 1));
    }

    function givenABlockIsRequested(start: number, size: number): void {
        parts.requested = [[start, start + size]];
    }

    async function whenTheBarIsDrawn(completed = 0): Promise<void> {
        bar = mount(PartBar, { props: { parts, completed } });
        await bar.vm.$nextTick();
    }

    function thenTheBoxesAre(state: string, expected: Box[]): void {
        const boxes = bar.findAll(`svg .${state}`).map((box) => ({
            x: Number(box.attributes('x')),
            y: Number(box.attributes('y')),
            width: Number(box.attributes('width')),
            height: Number(box.attributes('height')),
        }));
        expect(boxes).toEqual(expected);
    }
});
