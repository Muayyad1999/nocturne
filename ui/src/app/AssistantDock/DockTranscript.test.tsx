// @vitest-environment happy-dom
/**
 * Staying at the end of a conversation, against the order a browser does
 * things in.
 *
 * happy-dom lays nothing out, so a scroll box stands in for the browser's: as
 * tall as what is in it, with a view the browser keeps inside, and frames
 * that report a scroll first and a change of size after it, as every browser
 * does. What the test decides is when a layout happens between two frames,
 * which on a real page is a matter of luck: about one approval card in a
 * thousand was left with its buttons below the fold. The heights are those of
 * the real page at 1280×720. `tests/assistant.spec.ts` holds the same on a
 * real one.
 */
import { act, type ReactNode } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { DockTranscript } from './DockTranscript';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

/** Everything that watches for a change of size, and the sizes it was last told. */
const watched = new Map<Element, { height: number | null; tell: () => void }>();

class StandInResizeObserver {
  private readonly targets = new Set<Element>();
  constructor(private readonly callback: () => void) {}
  observe(target: Element): void {
    this.targets.add(target);
    watched.set(target, { height: null, tell: () => this.callback() });
  }
  disconnect(): void {
    for (const target of this.targets) watched.delete(target);
  }
}

class Browser {
  /** How much of the transcript is in view. */
  view = 557;
  private top = 0;
  private scrolled = false;

  constructor(private readonly log: HTMLElement) {
    Object.defineProperties(log, {
      scrollHeight: { get: () => this.layout().height },
      clientHeight: { get: () => this.layout().view },
      scrollTop: {
        get: () => this.layout().top,
        set: (top: number) => this.layout().move(top),
      },
    });
  }

  private get height(): number {
    const heights = [...this.log.querySelectorAll('[data-height]')].map((element) => Number(element.getAttribute('data-height')));
    return Math.max(heights.reduce((sum, height) => sum + height, 0), this.view);
  }

  private move(top: number): void {
    const inside = Math.min(Math.max(top, 0), this.height - this.view);
    if (inside === this.top) return;
    this.top = inside;
    this.scrolled = true;
  }

  /** Works out where everything is, and moves the view back inside a transcript that got shorter. */
  layout(): this {
    this.move(this.top);
    return this;
  }

  frame(): void {
    if (this.scrolled) {
      this.scrolled = false;
      act(() => this.log.dispatchEvent(new Event('scroll')));
    }
    this.layout();
    const tell = new Set<() => void>();
    for (const [target, seen] of watched) {
      const height = target === this.log ? this.view : this.height;
      if (seen.height !== height) tell.add(seen.tell);
      seen.height = height;
    }
    for (const told of tell) told();
  }

  /** The reader scrolls. */
  read(top: number): void {
    this.layout().move(top);
    this.frame();
  }

  /** How much there is below what is in view. */
  get below(): number {
    this.layout();
    return this.height - this.top - this.view;
  }
}

const card = (height: number, key: string) => <div key={key} role="group" data-height={height} />;
/** What stands above the card: the question, the steps, the padding. */
const above = (height: number) => <div key="above" data-height={height} />;

let root: Root;
let host: HTMLElement;
let browser: Browser;
/** Something at the end needs the reader. */
let waiting: boolean;

/**
 * Draws the transcript, as a task of its own: what waits for the end of one
 * has run. What is said comes and goes inside an element of its own, as it
 * does in the real one.
 */
async function show(...content: ReactNode[]): Promise<void> {
  await act(async () =>
    root.render(
      <DockTranscript waiting={waiting}>
        <div>{content}</div>
      </DockTranscript>,
    ),
  );
}

/** Whether the reader is told that something waits for them further down. */
const line = () => host.textContent?.includes('The assistant is waiting for you') ?? false;

beforeEach(async () => {
  watched.clear();
  waiting = false;
  vi.stubGlobal('ResizeObserver', StandInResizeObserver);
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
  await show();
  browser = new Browser(host.querySelector<HTMLElement>('[role="log"]')!);
  browser.frame();
});

afterEach(() => {
  act(() => root.unmount());
  document.body.replaceChildren();
});

describe('a transcript whose reader is at the end', () => {
  it('shows the whole of the next card, when the view was moved between the last one going and this one coming', async () => {
    await show(above(214), card(483, 'second'));
    browser.frame();
    expect(browser.below).toBe(0);

    // The last card is answered and goes. Something asks where things are, and
    // the browser moves the view up into the transcript that is left.
    await show(above(214));
    browser.layout();
    // Before any frame, the next card is there: 32px more than the view holds.
    await show(above(252), card(337, 'third'));
    // The frame reports the browser's own scroll first, and it used to be
    // taken for the reader's.
    browser.frame();
    expect(browser.below).toBe(0);
    browser.frame();
    expect(browser.below).toBe(0);
  });

  it('shows the whole of the next card when it leaves the transcript exactly as tall as it was', async () => {
    await show(above(214), card(483, 'first'));
    browser.frame();
    await show(above(214));
    browser.layout();
    await show(above(214), card(483, 'second'));
    // Nothing changed size since the last frame, so no change is reported.
    browser.frame();
    browser.frame();
    expect(browser.below).toBe(0);
  });

  it('follows a card that grows before the scroll to its first size was reported', async () => {
    await show(above(300), card(400, 'one'));
    browser.frame();
    await show(above(300), card(437, 'one'));
    browser.frame();
    expect(browser.below).toBe(0);
  });

  it('keeps the end in view when the room for it shrinks', async () => {
    // Typing is not held back while a question is open: every new line in the
    // message field takes its height from the transcript.
    await show(above(300), card(400, 'one'));
    browser.frame();
    browser.frame();
    for (const view of [537, 517, 417]) {
      browser.view = view;
      browser.frame();
      expect(browser.below, `a view of ${view}px`).toBe(0);
    }
    // Also when it shrinks while the last scroll is still to be reported.
    await show(above(300), card(500, 'one'));
    browser.frame();
    browser.view = 357;
    browser.frame();
    expect(browser.below).toBe(0);
    // The message is sent and its field is one line again. There is less to
    // scroll, so the browser moves the view, and says so before anything else.
    browser.view = 557;
    browser.layout();
    browser.frame();
    await show(above(300), card(500, 'one'), card(300, 'two'));
    browser.frame();
    expect(browser.below).toBe(0);
  });

  it('is at the end of the next conversation, having read the beginning of the last', async () => {
    await show(above(2_000));
    browser.frame();
    browser.read(0);
    expect(browser.below).toBeGreaterThan(1_000);
    // Another chat is chosen: for a moment there is nothing to scroll.
    await show(above(60));
    browser.frame();
    await show(above(900), card(400, 'asked in the other chat'));
    browser.frame();
    expect(browser.below).toBe(0);
  });
});

describe('a transcript whose reader has scrolled up', () => {
  it('is left where it is, whatever comes and goes below', async () => {
    await show(above(900), card(400, 'one'));
    browser.frame();
    browser.read(200);
    const where = browser.below;
    await show(above(900), card(400, 'one'), card(300, 'two'));
    browser.frame();
    expect(browser.below).toBe(where + 300);
    await show(above(900), card(400, 'one'));
    browser.frame();
    expect(browser.below).toBe(where);
    browser.view = 500;
    browser.frame();
    expect(browser.below).toBe(where + 57);
  });

  it('is believed when it scrolls away in the same frame as something arrives', async () => {
    await show(above(900));
    browser.frame();
    browser.frame();
    // The text grows and the reader scrolls: one frame reports both.
    await show(above(918));
    browser.read(100);
    browser.frame();
    expect(browser.below).toBe(918 - 100 - 557);
  });

  it('is told that something waits at the end, and is taken there', async () => {
    await show(above(900), card(400, 'one'));
    browser.frame();
    browser.read(200);
    // Reading, with nothing that needs them: nothing to say.
    expect(line()).toBe(false);

    waiting = true;
    await show(above(900), card(400, 'one'), card(300, 'two'));
    browser.frame();
    expect(line()).toBe(true);
    act(() => host.querySelector('button')?.click());
    expect(browser.below).toBe(0);
    expect(line()).toBe(false);
    // The keyboard is not left on a button that has gone.
    expect(document.activeElement).toBe(host.querySelector('[role="log"]'));
    // What comes next is followed again, and needs no line.
    await show(above(900), card(400, 'one'), card(483, 'three'));
    browser.frame();
    browser.frame();
    expect(browser.below).toBe(0);
    expect(line()).toBe(false);

    // Whoever goes up again, past a question that still waits, is told again,
    // until they are back or it is answered.
    browser.read(0);
    expect(line()).toBe(true);
    browser.read(5_000);
    expect(line()).toBe(false);
    browser.read(0);
    waiting = false;
    await show(above(900), card(400, 'one'));
    expect(line()).toBe(false);
  });

  it('is not sent to an end that is in view', async () => {
    await show(above(2_000));
    browser.frame();
    browser.read(0);
    // Another chat is chosen, and all of it fits. The view was at the top and
    // still is: no scroll says that this is the end as well.
    waiting = true;
    await show(above(60), card(300, 'asked in the other chat'));
    browser.frame();
    expect(line()).toBe(false);
  });

  it('is followed again once it is back at the end', async () => {
    await show(above(900));
    browser.frame();
    browser.read(0);
    browser.read(330);
    await show(above(900), card(400, 'one'));
    browser.frame();
    expect(browser.below).toBe(0);
  });
});
