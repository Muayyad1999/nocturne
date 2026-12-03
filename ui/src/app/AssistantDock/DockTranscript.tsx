import { useEffect, useRef, type ReactNode } from 'react';
import styles from './AssistantDock.module.css';

/** How close to the end counts as "following the conversation". */
const FOLLOW_THRESHOLD = 32;

/**
 * The dock's scrollable transcript area. While the reader is at the end, it
 * stays at the end as content arrives; once they scroll up to read, it leaves
 * them where they are.
 */
export function DockTranscript({ children }: { children: ReactNode }) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const following = useRef(true);
  /** How tall the transcript was when it last measured its content. */
  const measured = useRef<number | null>(null);

  useEffect(() => {
    const scroll = scrollRef.current;
    const content = contentRef.current;
    if (!scroll || !content) return;
    const observer = new ResizeObserver(() => {
      if (following.current) scroll.scrollTop = scroll.scrollHeight;
      measured.current = scroll.scrollHeight;
    });
    observer.observe(content);
    return () => observer.disconnect();
  }, []);

  return (
    <div
      ref={scrollRef}
      className={styles.transcript}
      role="log"
      aria-label="Conversation"
      tabIndex={0}
      onScroll={(event) => {
        const { scrollTop, scrollHeight, clientHeight } = event.currentTarget;
        // A scroll is reported a frame after it happened: the follow above,
        // or the browser keeping the view inside a transcript that got
        // shorter. Whatever arrived in between is already in the live
        // height, and judged by that alone the follow's own scroll read as
        // the reader leaving the end — an approval card that grew a moment
        // after it appeared was then left with its buttons under the fold.
        // At the end of what was last measured, or of what is there now,
        // is at the end.
        const height = Math.min(measured.current ?? scrollHeight, scrollHeight);
        following.current = height - scrollTop - clientHeight < FOLLOW_THRESHOLD;
      }}
    >
      <div ref={contentRef} className={styles.transcriptContent}>
        {children}
      </div>
    </div>
  );
}
