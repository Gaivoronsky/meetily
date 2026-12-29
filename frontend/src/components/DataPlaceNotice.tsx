import React, { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { usePlatform } from '@/hooks/usePlatform';
import { showFormerData, type DataPlaceNews } from '@/lib/dataPlace';

const Path = ({ children }: { children: React.ReactNode }) => <span className="selectable [overflow-wrap:anywhere]">{children}</span>;

/** After a restart: what became of the folder with the data. Told until the user has closed it. */
export function DataPlaceNotice() {
  const isMac = usePlatform() === 'macos';
  const [isOpen, setIsOpen] = useState(false);
  /** Stays while the dialog fades out */
  const [news, setNews] = useState<DataPlaceNews | null>(null);

  useEffect(() => {
    if (!isMac) return;
    const load = async () => {
      try {
        const news = await invoke<DataPlaceNews | null>('get_data_place_news');
        setNews(news);
        setIsOpen(news !== null);
      } catch (error) {
        console.error('Failed to ask for the place of the data:', error);
      }
    };
    void load();
  }, [isMac]);

  if (!news) return null;
  const { is_done, kind, place, kept, problem } = news;

  const close = async () => {
    setIsOpen(false);
    try {
      await invoke('data_place_news_read');
    } catch (error) {
      console.error('It will be told again at the next start:', error);
    }
  };

  const title = !is_done ? 'The folder of the data was not changed'
    : kind === 'copy' ? 'The data has moved'
    : kind === 'use' ? 'Meetily uses the data of the other folder now'
    : 'Meetily has begun with a new, empty folder';
  return (
    <Dialog open={isOpen} onOpenChange={(open) => { if (!open) void close(); }}>
      <DialogContent className="max-w-md">
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
          <DialogDescription>{is_done ? 'It is in' : 'It is still in'} <Path>{place}</Path></DialogDescription>
        </DialogHeader>
        <div className="space-y-2 text-sm text-ink-muted">
          {!is_done && <><p className="selectable">{problem}</p><p>Your meetings are where they were, and nothing is lost.</p></>}
          {is_done && kind === 'copy' && <p>The copy was checked. The old folder is still in <Path>{kept}</Path>. When you have seen that everything is here, you can put it into the Trash.</p>}
          {is_done && kind === 'use' && <p>What you had before is in <Path>{kept}</Path>. To go back, choose that folder in Settings &gt; Application &gt; Meetings and transcripts.</p>}
          {is_done && kind === 'empty' && <p>The folder with your meetings could not be used: <Path>{kept}</Path>. They stay in it. When it is there again, finish the first setup, and then choose it in Settings &gt; Application &gt; Meetings and transcripts.</p>}
        </div>
        <DialogFooter>
          {is_done && kind !== 'empty' && <Button variant="secondary" onClick={showFormerData}>Show the old folder</Button>}
          <Button onClick={close}>OK</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
