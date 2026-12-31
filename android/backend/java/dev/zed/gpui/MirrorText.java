package dev.zed.gpui;

/** What the keyboard's copy of a field is compared by. Without Android, so that it can be tried anywhere. */
final class MirrorText {
    /** What a field that hides its text says it holds, once for each character. */
    private static final char HIDDEN = '\u2022';

    private MirrorText() {}

    /**
     * Whether the pushed text differs from the mirror over the text that both cover. The
     * mirror holds the text around the selection, so the window moves as the caret does, and
     * a push after one of the keyboard's own edits covers a shifted range of the same text.
     * Only the shared range is compared: it is the text the keyboard saw, and a change there
     * is one its edits do not explain. Two windows that share no text differ unless both are empty.
     *
     * <p>A field that hides its text pushes dots, where the mirror has what was just typed. That
     * is no other text as long as there is as much of it. Taken for one, it would restart the
     * keyboard at every key, and a keyboard that shows its digits goes back to its letters then.
     */
    static boolean differs(int base, CharSequence mirror, int nextBase, String text) {
        if (hides(text)) return nextBase != base || text.length() != mirror.length();
        int start = Math.max(base, nextBase);
        int end = Math.min(base + mirror.length(), nextBase + text.length());
        if (start >= end) return mirror.length() != 0 || !text.isEmpty();
        return !mirror.subSequence(start - base, end - base).toString()
                .equals(text.substring(start - nextBase, end - nextBase));
    }

    private static boolean hides(String text) {
        for (int i = 0; i < text.length(); i++) {
            if (text.charAt(i) != HIDDEN) return false;
        }
        return !text.isEmpty();
    }
}
