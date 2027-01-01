import React, { useRef, useState } from 'react';
import { usePathname, useRouter } from 'next/navigation';
import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { ConfirmationModal } from '@/components/ConfirmationModel/confirmation-modal';
import { type CurrentMeeting, useSidebar } from '@/components/Sidebar/SidebarProvider';
import { useSpeakerQueue } from '@/contexts/SpeakerQueueContext';
import { forgetMeetingCard } from '@/hooks/useMeetingCards';
import { errorText } from '@/lib/utils';
import { VoicesAPI } from '@/lib/voices';
import { RenameDialog } from './RenameDialog';

/** Rename and delete a meeting, wherever it is shown. `dialogs` has to be rendered. */
export function useMeetingActions() {
  const router = useRouter();
  const pathname = usePathname();
  const speakerQueue = useSpeakerQueue();
  const { currentMeeting, setCurrentMeeting, meetings, setMeetings } = useSidebar();
  const [renamed, setRenamed] = useState<CurrentMeeting | null>(null);
  const [deleted, setDeleted] = useState<(CurrentMeeting & { hasSample: boolean }) | null>(null);
  // Apart from the meeting, whose title is still read while the question fades out
  const [isDeleteOpen, setIsDeleteOpen] = useState(false);
  /** How often a question was asked for. The last one counts */
  const asked = useRef(0);

  const rename = async ({ id }: CurrentMeeting, title: string) => {
    if (!title) {
      toast.error('A meeting needs a title');
      return;
    }
    try {
      await invoke('api_save_meeting_title', { meetingId: id, title });
      setMeetings(meetings.map((meeting) => (meeting.id === id ? { ...meeting, title } : meeting)));
      if (currentMeeting?.id === id) setCurrentMeeting({ id, title });
      setRenamed(null);
    } catch (error) {
      console.error('Failed to update meeting title:', error);
      toast.error('Could not rename the meeting', { description: errorText(error) });
    }
  };

  const remove = async ({ id }: CurrentMeeting) => {
    try {
      await invoke('api_delete_meeting', { meetingId: id });
      speakerQueue?.skip(id);
      setMeetings(meetings.filter((meeting) => meeting.id !== id));
      forgetMeetingCard(id);
      toast.success('Meeting deleted', { description: 'Files in its recording folder were not deleted.' });
      if (currentMeeting?.id === id) setCurrentMeeting({ id: 'intro-call', title: '+ New Call' });
      // On this page only the open meeting can be deleted
      if (pathname === '/meeting-details') router.push('/meetings');
    } catch (error) {
      console.error('Failed to delete meeting:', error);
      toast.error('Could not delete the meeting', { description: errorText(error) });
    }
  };

  const startDelete = async (meeting: CurrentMeeting) => {
    const question = ++asked.current;
    let hasSample = false;
    try {
      // First: the user agrees to what the question says
      hasSample = (await VoicesAPI.list()).some(({ meeting_id }) => meeting_id === meeting.id);
    } catch (error) {
      console.error('Failed to load the voices:', error);
    }
    if (question !== asked.current) return;
    setDeleted({ ...meeting, hasSample });
    setIsDeleteOpen(true);
  };

  const dialogs = (
    <>
      {renamed && (
        <RenameDialog
          title={renamed.title}
          onSave={(title) => rename(renamed, title)}
          onClose={() => setRenamed(null)}
        />
      )}
      <ConfirmationModal
        isOpen={isDeleteOpen}
        text={`Delete “${deleted?.title}” with its transcript, summary, notes and tasks from Tandem? Files in its recording folder, such as the audio and a copy of the transcript, stay on this computer.${deleted?.hasSample ? ' A sample of a voice that was taken from it stays with the person.' : ''} This action cannot be undone.`}
        onConfirm={() => {
          if (deleted) void remove(deleted);
          setIsDeleteOpen(false);
        }}
        onCancel={() => setIsDeleteOpen(false)}
      />
    </>
  );

  return { startRename: setRenamed, startDelete, dialogs };
}
