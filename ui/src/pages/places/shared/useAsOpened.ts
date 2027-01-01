import { useState } from 'react';

/**
 * A record as it was when its form was opened. The page behind the form is
 * read again when somebody else writes; the form must not follow, or what
 * they wrote would be taken for a change of whoever sits here, and be put
 * back without a word. With the record it was opened with, its `rev` is the
 * old one too, and the door says that somebody was faster.
 */
export function useAsOpened<T>(read: { data: T | undefined; isFetching: boolean }): T | undefined {
  const [opened, setOpened] = useState<{ data: T }>();
  // What is only remembered from earlier is not waited for twice: it is being
  // read again right now, and the form opens with the answer.
  if (!opened && read.data !== undefined && !read.isFetching) {
    const now = { data: read.data };
    setOpened(now);
    return now.data;
  }
  return opened?.data;
}
