import { useCallback, useEffect, useRef, useState } from 'react';
import { toast } from 'sonner';
import { asMessage } from '@/lib/messages';
import { PeopleAPI, type Person } from '@/lib/people';
import { errorText } from '@/lib/utils';

/** The people of all meetings. `people` is null until they are loaded. */
export function usePeople() {
  const [people, setPeople] = useState<Person[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  /** How often they were asked for. An older answer that comes late can still have somebody who is gone. */
  const asked = useRef(0);

  const reload = useCallback(() => {
    const question = ++asked.current;
    setError(null);
    PeopleAPI.list()
      .then((loaded) => { if (question === asked.current) setPeople(loaded); })
      .catch((reason) => {
        if (question !== asked.current) return;
        // An old list would hide that something is wrong
        setPeople(null);
        setError(errorText(reason));
      });
  }, []);
  useEffect(reload, [reload]);

  /** Shows the people whom `PeopleAPI` gives after a change. False if it did not work: the user has read why then. */
  const change = useCallback(async (next: Promise<Person[]>) => {
    try {
      const changed = await next;
      asked.current += 1;
      setPeople(changed);
      setError(null);
      return true;
    } catch (reason) {
      toast.error(...asMessage(errorText(reason)));
      // Somebody can be gone meanwhile
      reload();
      return false;
    }
  }, [reload]);

  return { people, error, reload, change };
}
