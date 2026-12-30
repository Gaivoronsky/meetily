import { useRef, useState } from 'react';

/**
 * For a window that asks something. It takes one answer at a time, and none after one that has worked: it can still be
 * clicked while it fades away. In refs, because two clicks can come before the next render, and a state lets both through.
 */
export function useSingleAnswer() {
  /** For the buttons */
  const [isBusy, setIsBusy] = useState(false);
  const isRunning = useRef(false);
  const answered = useRef<number | null>(null);

  /** `opening` is another number each time the window opens. True if the work was done now, and has worked */
  const answer = async (opening: number, work: () => Promise<boolean>) => {
    if (isRunning.current || answered.current === opening) return false;
    isRunning.current = true;
    setIsBusy(true);
    try {
      const isDone = await work();
      if (isDone) answered.current = opening;
      return isDone;
    } finally {
      isRunning.current = false;
      setIsBusy(false);
    }
  };

  return { isBusy, answer };
}
