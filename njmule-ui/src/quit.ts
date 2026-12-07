// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import { mac } from './places';

/**
 * Whether {@code e} is a fresh Ctrl+Q, which quits the desktop app on Windows and Linux; on macOS the application
 * menu's ⌘Q already does, and a browser page has nothing to quit.
 */
export function isQuitKey(e: KeyboardEvent, desktop: boolean): boolean {
    return (
        desktop &&
        !mac() &&
        !e.repeat &&
        e.ctrlKey &&
        !e.metaKey &&
        !e.altKey &&
        !e.shiftKey &&
        e.key.toLowerCase() === 'q'
    );
}
