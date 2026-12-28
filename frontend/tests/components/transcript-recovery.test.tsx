import React from 'react';
import { afterAll, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import type { MeetingMetadata, StoredTranscript } from '../../src/services/indexedDBService';

// The real dialog needs a browser to open
const originalDialog = { ...await import('../../src/components/ui/dialog') };
const originalSonner = { ...await import('sonner') };
afterAll(() => {
  mock.module('../../src/components/ui/dialog', () => originalDialog);
  mock.module('sonner', () => originalSonner);
});
const Pass = ({ children }: { children?: React.ReactNode }) => <>{children}</>;
mock.module('../../src/components/ui/dialog', () => ({
  ...originalDialog,
  Dialog: ({ open, children }: { open: boolean; children: React.ReactNode }) => (open ? <>{children}</> : null),
  DialogContent: Pass, DialogHeader: Pass, DialogTitle: Pass, DialogDescription: Pass,
}));
const error = mock((_message: string) => {});
mock.module('sonner', () => ({ ...originalSonner, toast: { ...originalSonner.toast, error } }));
const { TranscriptRecovery } = await import('../../src/components/TranscriptRecovery');

const meeting = (meetingId: string, title: string): MeetingMetadata => ({
  meetingId, title, startTime: 1, lastUpdated: 1, transcriptCount: 1, savedToSQLite: false,
});

test('deleting asks first, and then the next meeting is shown', async () => {
  const onDelete = mock(async (_id: string) => {});
  function Page() {
    const [meetings, setMeetings] = React.useState([meeting('a', 'First'), meeting('b', 'Second')]);
    return (
      <TranscriptRecovery
        isOpen
        onClose={() => {}}
        recoverableMeetings={meetings}
        onRecover={async () => {}}
        onDelete={async (id) => {
          await onDelete(id);
          setMeetings((all) => all.filter(({ meetingId }) => meetingId !== id));
        }}
        onLoadPreview={async (id) => [{
          meetingId: id, text: `Words of ${id}`, timestamp: '14:00:11', confidence: 1, sequenceId: 0, storedAt: 1, audio_start_time: 65,
        }]}
      />
    );
  }
  let view!: ReactTestRenderer;
  await act(async () => { view = create(<Page />); });
  const screen = () => JSON.stringify(view.toJSON());
  const deleteButtons = () => view.root.findAll((node) => node.type === 'button' && node.props.children === 'Delete');
  expect(screen()).toContain('Words of a');
  expect(screen()).toContain('01:05');

  await act(async () => { deleteButtons()[0].props.onClick(); });
  expect(onDelete).not.toHaveBeenCalled();
  expect(screen()).toContain('This cannot be undone');

  await act(async () => { deleteButtons()[1].props.onClick(); });
  expect(onDelete.mock.calls).toEqual([['a']]);
  expect(screen()).toContain('Words of b');
  expect(screen()).not.toContain('This cannot be undone');
  expect(error).not.toHaveBeenCalled();
});

test('a late answer does not show the words of another meeting', async () => {
  const answers = new Map<string, (transcripts: StoredTranscript[]) => void>();
  const line = (meetingId: string): StoredTranscript => ({
    meetingId, text: `Words of ${meetingId}`, timestamp: '14:00:11', confidence: 1, sequenceId: 0, storedAt: 1,
  });
  let view!: ReactTestRenderer;
  await act(async () => {
    view = create(
      <TranscriptRecovery
        isOpen
        onClose={() => {}}
        recoverableMeetings={[meeting('a', 'First'), meeting('b', 'Second')]}
        onRecover={async () => {}}
        onDelete={async () => {}}
        onLoadPreview={(id) => new Promise((resolve) => { answers.set(id, resolve); })}
      />,
    );
  });
  const screen = () => JSON.stringify(view.toJSON());
  const rows = view.root.findByType('ul').findAllByType('button');
  await act(async () => { rows[1].props.onClick(); });
  await act(async () => { answers.get('b')!([line('b')]); });
  await act(async () => { answers.get('a')!([line('a')]); });
  expect(screen()).toContain('Words of b');
  expect(screen()).not.toContain('Words of a');

  // The meeting has a line, so an empty answer means a failure and not a silent recording
  await act(async () => { rows[0].props.onClick(); });
  await act(async () => { answers.get('a')!([]); });
  expect(screen()).toContain('The transcript could not be loaded.');
});
