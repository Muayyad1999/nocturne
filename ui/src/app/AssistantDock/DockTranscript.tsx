import { ArrowDown, Hand } from 'lucide-react';
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { Button } from '@/design/Button';
import { Icon } from '@/design/Icon';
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

export interface DockTranscriptProps {
  children: ReactNode;
  /**
   * The end of the transcript asks the reader for something. It does not wait
   * for ever, so whoever is reading further up is told, with a way there.
   */
  waiting?: boolean;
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
export function DockTranscript({ children, waiting = false }: DockTranscriptProps) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const following = useRef(true);
  /** The same for the screen, as far as it shows it: the reader is further up. */
  const [away, setAway] = useState(false);
  /** The transcript as it was when its end was last found. */
  const settled = useRef<Extent | null>(null);

  useEffect(() => {
    const scroll = scrollRef.current;
    const content = contentRef.current;
    if (!scroll || !content) return;

    // A move of the reader's that has not been reported yet is taken back by
    // this when something comes in the same instant, and they make it again.
    // To tell it from the browser's is not always possible, and the other
    // mistake would leave a question out of view.
    const settle = () => {
      const now = extentOf(scroll);
      // With all of it in view there is nowhere else to be: whoever had
      // scrolled up in the last conversation is at the end of this one.
      if (now.height <= now.view) following.current = true;
      if (following.current) scroll.scrollTop = now.height;
      settled.current = now;
      setAway(!following.current);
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

  const goToEnd = () => {
    const scroll = scrollRef.current;
    if (!scroll) return;
    following.current = true;
    scroll.scrollTop = scroll.scrollHeight;
    setAway(false);
    // The button goes with the line it is in, and the focus with the button.
    scroll.focus({ preventScroll: true });
  };

  return (
    <>
      <div
        ref={scrollRef}
        className={styles.transcript}
        role="log"
        aria-label="Conversation"
        tabIndex={0}
        onScroll={(event) => {
          // A scroll is reported a frame after it happened, and what grew or
          // shrank in the meantime is in the transcript already. The end of
          // it as it last was, and the end as it is now, are both the end.
          const top = event.currentTarget.scrollTop;
          const now = extentOf(event.currentTarget);
          following.current = atEnd(top, now) || (settled.current !== null && atEnd(top, settled.current));
          setAway(!following.current);
        }}
      >
        <div ref={contentRef} className={styles.transcriptContent}>
          {children}
        </div>
      </div>
      {waiting && away && (
        <p className={styles.waiting}>
          <Icon icon={Hand} size={13} />
          <span>The assistant is waiting for you</span>
          <Button size="sm" variant="ai" icon={ArrowDown} onClick={goToEnd}>
            Show
          </Button>
        </p>
      )}
    </>
  );
}
