import { useEffect, useRef, type ReactNode } from 'react';
import styles from './AssistantDock.module.css';

/** How close to the end counts as "following the conversation". */
const FOLLOW_THRESHOLD = 32;

/** How tall the transcript is, and how much of it is in view. */
interface Extent {
  height: number;
  view: number;
}

function extentOf(scroll: HTMLElement): Extent {
  return { height: scroll.scrollHeight, view: scroll.clientHeight };
}

function atEnd(top: number, { height, view }: Extent): boolean {
  return height - top - view < FOLLOW_THRESHOLD;
}

/**
 * The dock's scrollable transcript area. While the reader is at the end, it
 * stays at the end as content arrives; once they scroll up to read, it leaves
 * them where they are.
 *
 * Whether they did is read from where the view is, because a reader has many
 * ways to move it and only some of them can be heard. But the browser moves it
 * too: when the transcript gets shorter it moves the view up to stay inside.
 * So nothing may come and go without the end being found again, or its move
 * is taken for the reader's, and the approval card that comes next is left
 * with its buttons below the fold.
 */
export function DockTranscript({ children }: { children: ReactNode }) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const following = useRef(true);
  /** The transcript as it was when its end was last found. */
  const settled = useRef<Extent | null>(null);

  useEffect(() => {
    const scroll = scrollRef.current;
    const content = contentRef.current;
    if (!scroll || !content) return;

    const settle = () => {
      const now = extentOf(scroll);
      // With all of it in view there is nowhere else to be: whoever had
      // scrolled up in the last conversation is at the end of this one.
      if (now.height <= now.view) following.current = true;
      if (following.current) scroll.scrollTop = now.height;
      settled.current = now;
    };

    // What comes and what goes, before anything else happens. A change of
    // size is reported once a frame, after the scrolls of that frame: when
    // one card went and the next one came between two frames, the browser had
    // moved the view up in between, and all there was to see of it was a view
    // that had left the end.
    const contents = new MutationObserver(settle);
    contents.observe(content, { childList: true, subtree: true });
    // And what only changes size: text that is being written, and the room
    // there is for it, which the message field takes from as it grows.
    const sizes = new ResizeObserver(settle);
    sizes.observe(content);
    sizes.observe(scroll);
    return () => {
      contents.disconnect();
      sizes.disconnect();
    };
  }, []);

  return (
    <div
      ref={scrollRef}
      className={styles.transcript}
      role="log"
      aria-label="Conversation"
      tabIndex={0}
      onScroll={(event) => {
        // A scroll is reported a frame after it happened, and what grew or
        // shrank in the meantime is in the transcript already. The end of it
        // as it last was, and the end as it is now, are both the end.
        const top = event.currentTarget.scrollTop;
        const now = extentOf(event.currentTarget);
        following.current = atEnd(top, now) || (settled.current !== null && atEnd(top, settled.current));
      }}
    >
      <div ref={contentRef} className={styles.transcriptContent}>
        {children}
      </div>
    </div>
  );
}
