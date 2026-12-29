import { CohereAPI, cohereModelAbout } from '@/lib/cohere';
import { TinyAsrModelManager, type ListedEngine, type TinyAsrModelManagerProps } from './TinyAsrModelManager';

const COHERE: ListedEngine = {
  provider: 'cohere',
  name: 'Cohere',
  title: 'Cohere models',
  description: (
    <>
      Arabic, Chinese, Dutch, English, French, German, Greek, Italian, Japanese, Korean, Polish, Portuguese, Spanish and Vietnamese. Speech in any other
      language, such as Russian, is written down wrongly.
    </>
  ),
  about: cohereModelAbout,
  api: CohereAPI,
};

/** The models of Cohere Transcribe 2, in a list like that of TinyASR */
export function CohereModelManager(props: Omit<TinyAsrModelManagerProps, 'engine'>) {
  return <TinyAsrModelManager {...props} engine={COHERE} />;
}
