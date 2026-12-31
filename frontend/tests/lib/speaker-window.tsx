import { act, type ReactTestInstance } from 'react-test-renderer';
import type { Person } from '../../src/lib/people';
import type { MeetingSpeaker } from '../../src/lib/speakers';

// For the tests that open the window of a speaker

export const textOf = (node: ReactTestInstance | string): string => (typeof node === 'string' ? node : node.children.map(textOf).join(''));
export const person = (id: string, name: string, meetings: number): Person => ({ id, name, meetings, seconds: 60, last: null });
export const named = (key: string, name: string | null, person_id: string | null): MeetingSpeaker => ({ key, name, seconds: 30, person_id });

/** What the user does in the window of a speaker */
export const windowIn = (root: () => ReactTestInstance) => {
  const field = () => root().findAll(({ type, props }) => type === 'input' && props.role === 'combobox')[0].props;
  /** Without the one that saves */
  const buttons = () => root().findAllByType('button').filter(({ props }) => props.type === 'button');
  const options = () => root().findAll(({ type, props }) => typeof type === 'string' && props.role === 'option');
  /** "Remember this voice" */
  const box = () => root().findAll(({ type, props }) => type === 'input' && props.type === 'checkbox')[0]?.props;
  return {
    field, buttons, options, box,
    type: (value: string) => { act(() => field().onChange({ target: { value } })); },
    save: () => act(async () => root().findByType('form').props.onSubmit({ preventDefault() {} })),
    press: (label: string) => act(async () => buttons().find((button) => textOf(button) === label)!.props.onClick()),
    tick: (checked = true) => { act(() => box().onChange({ target: { checked } })); },
    /** Name and what is said about it */
    offered: () => options().map(({ children }) => children.map(textOf)),
    choose: (index: number) => act(async () => options()[index].props.onClick()),
    shown: () => textOf(root()),
  };
};
