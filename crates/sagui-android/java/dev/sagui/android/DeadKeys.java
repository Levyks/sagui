package dev.sagui.android;

import java.util.function.IntBinaryOperator;

/**
 * The accent of a dead key until the key that it goes on. It has no Android types, so
 * that it can be tried on the desktop.
 */
final class DeadKeys {
    /** {@code KeyCharacterMap.getDeadChar}: an accent on a character, or 0. */
    private final IntBinaryOperator combine;
    private int accent;

    DeadKeys(IntBinaryOperator combine) {
        this.combine = combine;
    }

    boolean waiting() {
        return accent != 0;
    }

    void forget() {
        accent = 0;
    }

    /** A dead key was pressed. Returns what to type now. */
    String dead(int next) {
        int before = accent;
        // Twice the same types the accent itself.
        accent = next == before ? 0 : next;
        return before == 0 ? "" : text(before);
    }

    /** What to type for a key that gives {@code c}. */
    String typed(int c) {
        int before = accent;
        accent = 0;
        if (before == 0) return text(c);
        if (c == ' ') return text(before);
        int both = combine.applyAsInt(before, c);
        return both != 0 ? text(both) : text(before) + text(c);
    }

    private static String text(int c) {
        return new String(Character.toChars(c));
    }
}
