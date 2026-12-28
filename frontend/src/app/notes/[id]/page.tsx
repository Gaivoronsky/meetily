import React from 'react';
import { Clock, Users, Calendar } from 'lucide-react';
import { PageHeader } from '@/components/ui/page-header';

interface PageProps {
  params: {
    id: string;
  };
}

interface Note {
  title: string;
  date: string;
  time?: string;
  attendees?: string[];
  tags: string[];
  content: string;
}

export function generateStaticParams() {
  // Return all possible note IDs
  return [
    { id: 'team-sync-dec-26' },
    { id: 'product-review' },
    { id: 'project-ideas' },
    { id: 'action-items' }
  ];
}

const NotePage = ({ params }: PageProps) => {
  // This would normally come from your database
  const sampleData: Record<string, Note> = {
    'team-sync-dec-26': {
      title: 'Team Sync - Dec 26',
      date: '2024-12-26',
      time: '10:00 AM - 11:00 AM',
      attendees: ['John Doe', 'Jane Smith', 'Mike Johnson'],
      tags: ['Team Sync', 'Weekly', 'Product'],
      content: `
# Meeting Summary
Team sync discussion about Q1 2024 goals and current project status.

## Agenda Items
1. Project Status Updates
2. Q1 2024 Planning
3. Team Concerns & Feedback

## Key Decisions
- Prioritized mobile app development for Q1
- Scheduled weekly design reviews
- Added two new features to the roadmap

## Action Items
- [ ] John: Create project timeline
- [ ] Jane: Schedule design review meetings
- [ ] Mike: Update documentation

## Notes
- Discussed current project bottlenecks
- Reviewed customer feedback from last release
- Planned resource allocation for upcoming sprint
      `
    },
    'product-review': {
      title: 'Product Review',
      date: '2024-12-26',
      time: '2:00 PM - 3:00 PM',
      attendees: ['Sarah Wilson', 'Tom Brown', 'Alex Chen'],
      tags: ['Product', 'Review', 'Quarterly'],
      content: `
# Product Review Meeting

## Overview
Quarterly product review session with stakeholders.

## Discussion Points
1. Q4 Performance Review
2. Feature Prioritization
3. Customer Feedback Analysis

## Action Items
- [ ] Update product roadmap
- [ ] Schedule user research sessions
- [ ] Review competitor analysis
      `
    },
    'project-ideas': {
      title: 'Project Ideas',
      date: '2024-12-26',
      tags: ['Ideas', 'Planning'],
      content: `
# Project Ideas

## New Features
1. AI-powered meeting summaries
2. Calendar integration
3. Team collaboration tools

## Improvements
- Enhanced search functionality
- Better note organization
- Real-time collaboration
      `
    },
    'action-items': {
      title: 'Action Items',
      date: '2024-12-26',
      tags: ['Tasks', 'Todo', 'Planning'],
      content: `
# Action Items

## High Priority
- [ ] Deploy v2.0 to production
- [ ] Fix critical security issues
- [ ] Complete user documentation

## Medium Priority
- [ ] Update dependencies
- [ ] Implement error tracking
- [ ] Add unit tests

## Low Priority
- [ ] Refactor legacy code
- [ ] Improve code documentation
- [ ] Setup development guidelines
      `
    }
  };

  const note = sampleData[params.id as keyof typeof sampleData];

  if (!note) {
    return (
      <div className="flex h-full flex-col">
        <PageHeader title="Note" />
        <p className="m-auto text-sm text-ink-muted">This note does not exist.</p>
      </div>
    );
  }

  return (
    <div className="flex h-full flex-col">
      <PageHeader title="Note" />
      <div className="min-h-0 flex-1 overflow-y-auto px-6 pb-8 pt-4">
        <article className="selectable mx-auto max-w-[640px]">
          <h1 className="text-xl font-semibold">{note.title}</h1>
          <div className="mt-2 flex flex-wrap gap-x-4 gap-y-1 text-sm text-ink-muted">
            <span className="flex items-center gap-1.5">
              <Calendar aria-hidden="true" className="size-3.5" /> {note.date}
            </span>
            {note.time && (
              <span className="flex items-center gap-1.5">
                <Clock aria-hidden="true" className="size-3.5" /> {note.time}
              </span>
            )}
            {note.attendees && (
              <span className="flex items-center gap-1.5">
                <Users aria-hidden="true" className="size-3.5" /> {note.attendees.join(', ')}
              </span>
            )}
          </div>
          <div className="mt-3 flex flex-wrap gap-1.5">
            {note.tags.map((tag) => (
              <span key={tag} className="rounded-sm bg-raised px-2 py-0.5 text-xs">{tag}</span>
            ))}
          </div>

          <div
            className="prose prose-sm mt-6 max-w-none prose-headings:font-semibold prose-h1:text-lg prose-h2:text-sm"
            dangerouslySetInnerHTML={{ __html: note.content.split('\n').map(line => {
              if (line.startsWith('# ')) {
                return `<h1>${line.slice(2)}</h1>`;
              } else if (line.startsWith('## ')) {
                return `<h2>${line.slice(3)}</h2>`;
              } else if (line.startsWith('- ')) {
                return `<li>${line.slice(2)}</li>`;
              }
              return line;
            }).join('\n') }}
          />
        </article>
      </div>
    </div>
  );
};

export default NotePage;
