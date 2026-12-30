# Tandem Privacy Policy

*Last updated: December 2026*

## Our Privacy-First Commitment

Tandem is built on the principle that your meeting data should remain private and under your control. This privacy policy explains how we handle data in our open-source meeting assistant.

## Data Processing Philosophy

### Local-First Processing
- **Meeting transcription**: Processed on your device using local models, unless you choose the voice model of a company for a finished meeting, or in the settings for every meeting. That is off by default
- **Audio recordings**: Never transmitted to external servers, except to a company that you choose for a meeting, for every meeting or for a dictation mode
- **Meeting content**: Remains on your infrastructure
- **AI summaries**: Generated locally or through your chosen LLM provider
- **Program of a call**: On macOS a meeting keeps the name and the identifier of the program in which its call was held, for example Zoom. It keeps no title of a window and no address. This stays on your device, and neither shared files nor Claude get it

### Your Data Ownership
- You own all meeting data, transcripts, and recordings
- Data is stored locally on your device
- No vendor lock-in - export your data anytime
- Complete control over data retention and deletion

## Usage Analytics

### What We Collect
Usage analytics is optional and off by default. When you choose to enable it, Tandem collects minimal, anonymized usage data:

**Application Usage:**
- Feature usage patterns (which tools you use most)
- Session duration and frequency
- Performance metrics (transcription success rates, error frequencies)
- UI interaction patterns (button clicks, navigation flows)

**Technical Metrics:**
- Application version and platform information
- Error logs and crash reports (anonymized)
- Performance benchmarks (processing times, resource usage)

### What We DON'T Collect
We never collect:
- ❌ Meeting content, transcripts, or recordings
- ❌ Personal information or identifiable data
- ❌ File names, meeting titles, or metadata
- ❌ Audio data or voice patterns
- ❌ Participant names or contact information
- ❌ LLM conversations or AI-generated content

### Why We Collect This Data
When enabled, analytics helps the makers of Meetily with:
- **Product Quality**: Identifying and fixing bugs that impact user experience
- **Performance Optimization**: Understanding resource usage and system bottlenecks
- **Security**: Detecting potential security issues and vulnerabilities
- **Feature Development**: Making data-driven decisions about new features
- **Open Source Sustainability**: Ensuring the project meets user needs effectively

### Analytics Implementation
- **Provider**: PostHog (privacy-focused analytics platform)
- **Who gets it**: The project of Meetily at PostHog. Tandem grew out of Meetily and has no statistics of its own
- **Default**: Off by default; analytics starts only after you enable it in settings
- **Anonymization**: All data linked to generated user IDs only - no personal identification
- **Data retention**: 12 months maximum, then automatically deleted
- **Encryption**: All data encrypted in transit using industry-standard protocols
- **Location**: Data processed in accordance with PostHog's privacy policy
- **Access Control**: Strictly limited to core development team members of Meetily

## Third-Party Services

### LLM Providers (Optional)
If you choose to use external LLM providers:
- **Anthropic Claude**: Subject to Anthropic's privacy policy
- **Groq**: Subject to Groq's privacy policy
- **Google Gemini**: Subject to Google's terms. With a key of an account without billing, Google may use the texts for its products
- **xAI Grok**: Subject to xAI's privacy policy
- **Local Ollama**: Processed entirely on your device

### Discuss in Claude (Optional)
**Discuss in Claude** opens the Claude app with a message that has the title, the date, the summary and the transcript of the meeting, or puts the meeting on the clipboard for you to paste. Tandem sends nothing: the message goes to Anthropic when you send it there, and a long text can be uploaded by the Claude app as soon as you paste it. Your private notes are not included.
- **Anthropic Claude**: Subject to Anthropic's privacy policy

### Voice Models of Companies (Optional)
If you choose one for a finished meeting, the sound of everybody in it is sent there with your own key. The sound of a dictation is sent if its mode uses one, together with the words of your vocabulary. ElevenLabs gets these words only if the mode allows it. If the live text is on, Deepgram and ElevenLabs get the sound while you speak, also that of a dictation that you discard.
- **Deepgram**, **ElevenLabs**, **OpenAI**, **Groq**: Subject to the privacy policy of the company

### Analytics Service (Optional)
- **PostHog**: Used for usage analytics when enabled
- **Data**: Only anonymized usage patterns, no meeting content
- **Control**: Completely optional, off by default, and user-controlled



## Your Privacy Rights

### Data Control
- **Access**: View all data stored locally on your device
- **Export**: Export your data in standard formats
- **Delete**: Remove all data from your device


### Analytics Transparency
- **Open source**: Full analytics implementation available for review in our source code
- **Opt-in**: New and existing installs have analytics disabled until you turn it on
- **Questions**: Ask the makers of Meetily, see [below](#contact)

## Data Security

### Local Security
- Data encrypted at rest using your device's security features
- No transmission of sensitive meeting data
- Standard file system permissions protect your data
- On macOS you can move the data to a folder of your choice. Tandem refuses folders that it knows to be synchronised with a cloud service. The old folder stays until you delete it, also with meetings that you delete in Tandem later

### Open Source Transparency
- Full source code available for security review
- Community-audited privacy implementations
- No hidden data collection or tracking

## Changes to This Policy

We will notify users of any material changes to this privacy policy through:
- Updates to this document in the repository, which is also in the help of the app
- Release notes for application updates
- In-app notifications for significant privacy changes

## Contact

- **Tandem**: [The issues of Tandem](https://github.com/Gaivoronsky/tandem/issues). Everybody can read them. The makers of Meetily do not support it
- **Usage analytics**: [The issues of Meetily](https://github.com/Zackriya-Solutions/meetily/issues)

## Open Source Commitment

As an open-source project under MIT license, you can:
- Review our complete privacy implementation
- Modify data handling to meet your requirements
- Deploy entirely on your own infrastructure
- Contribute to privacy improvements

---

*This privacy policy applies to Tandem. It is made from the one of [Meetily](https://github.com/Zackriya-Solutions/meetily) by Zackriya Solutions.*
