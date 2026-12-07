// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { afterEach, describe, expect, it, vi } from 'vitest';
import { isQuitKey } from '../quit';

describe('the key that quits', () => {
    let event: KeyboardEvent | undefined;
    let desktop = true;
    let quits = false;

    afterEach(() => {
        vi.unstubAllGlobals();
        event = undefined;
        desktop = true;
        quits = false;
    });

    it('should quit the desktop app on Ctrl+Q on Linux', () => {
        givenTheSystem('Linux x86_64');
        givenTheKeys({ key: 'q', ctrlKey: true });

        whenTheKeyIsRead();

        thenItQuits(true);
    });

    it('should quit the desktop app on Ctrl+Q with Caps Lock on Windows', () => {
        givenTheSystem('Win32');
        givenTheKeys({ key: 'Q', ctrlKey: true });

        whenTheKeyIsRead();

        thenItQuits(true);
    });

    it('should leave Ctrl+Q to the browser in the web interface', () => {
        givenTheSystem('Linux x86_64');
        givenABrowserPage();
        givenTheKeys({ key: 'q', ctrlKey: true });

        whenTheKeyIsRead();

        thenItQuits(false);
    });

    it('should leave quitting to the application menu on macOS', () => {
        givenTheSystem('MacIntel');
        givenTheKeys({ key: 'q', ctrlKey: true });

        whenTheKeyIsRead();

        thenItQuits(false);
    });

    it('should not quit on Ctrl+Shift+Q', () => {
        givenTheSystem('Linux x86_64');
        givenTheKeys({ key: 'Q', ctrlKey: true, shiftKey: true });

        whenTheKeyIsRead();

        thenItQuits(false);
    });

    it('should not quit on Ctrl+Alt+Q', () => {
        givenTheSystem('Win32');
        givenTheKeys({ key: 'q', ctrlKey: true, altKey: true });

        whenTheKeyIsRead();

        thenItQuits(false);
    });

    it('should not quit on a repeated Ctrl+Q', () => {
        givenTheSystem('Linux x86_64');
        givenTheKeys({ key: 'q', ctrlKey: true, repeat: true });

        whenTheKeyIsRead();

        thenItQuits(false);
    });

    it('should not quit on Q alone', () => {
        givenTheSystem('Linux x86_64');
        givenTheKeys({ key: 'q' });

        whenTheKeyIsRead();

        thenItQuits(false);
    });

    function givenTheSystem(platform: string): void {
        vi.stubGlobal('navigator', { ...navigator, platform });
    }

    function givenABrowserPage(): void {
        desktop = false;
    }

    function givenTheKeys(init: KeyboardEventInit): void {
        event = new KeyboardEvent('keydown', init);
    }

    function whenTheKeyIsRead(): void {
        quits = isQuitKey(event!, desktop);
    }

    function thenItQuits(expected: boolean): void {
        expect(quits).toBe(expected);
    }
});
