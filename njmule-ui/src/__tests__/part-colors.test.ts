// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { colord, extend } from 'colord';
import a11y from 'colord/plugins/a11y';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';

extend([a11y]);

// Read from disk: Vitest empties the style sheets a test imports.
const STYLES = ['themes.css', 'njmule.css']
    .map((name) => readFileSync(join(import.meta.dirname, '../styles', name), 'utf8'))
    .join('\n');

// WCAG 2.2, 1.4.11: what a graphic needs to be understood keeps 3:1 on what it touches.
const GRAPHIC = 3;

const THEMES = [
    'nord-light',
    'primer-light',
    'cupertino-light',
    'nord-dark',
    'primer-dark',
    'cupertino-dark',
    'dracula',
];

describe.each(THEMES)('the colours of the part bar in %s', (theme) => {
    let sheet: HTMLStyleElement;
    let contrasts: Record<string, number>;

    beforeEach(() => {
        sheet = document.createElement('style');
        sheet.textContent = STYLES;
        document.head.append(sheet);
        document.documentElement.dataset.theme = theme;
        document.documentElement.classList.toggle('dark', !theme.endsWith('-light'));
    });

    afterEach(() => sheet.remove());

    it('should tell the parts on disk from every missing one', () => {
        whenComparedWith('--nj-part-have', ['--nj-part-sources-min', '--nj-part-sources-max', '--nj-part-no-source']);
        thenEachStandsOut();
    });

    it('should tell the completed share and the parts without a source from the empty track', () => {
        whenComparedWith('--nj-part-track', ['--nj-part-done', '--nj-part-no-source']);
        thenEachStandsOut();
    });

    it('should show the edge of the bar on the pane', () => {
        whenComparedWith('--color-bg-default', ['--nj-part-edge']);
        thenEachStandsOut();
    });

    function whenComparedWith(ground: string, marks: string[]): void {
        contrasts = Object.fromEntries(marks.map((mark) => [mark, color(ground).contrast(color(mark))]));
    }

    function thenEachStandsOut(): void {
        for (const [mark, contrast] of Object.entries(contrasts)) {
            expect(contrast, mark).toBeGreaterThanOrEqual(GRAPHIC);
        }
    }

    function color(token: string) {
        const value = colord(getComputedStyle(document.documentElement).getPropertyValue(token).trim());
        expect(value.isValid(), token).toBe(true);
        return value;
    }
});
