/** The words of the backend, from the lowest. The highest fills all steps of a scale. */
const SPEEDS = ['Slow', 'Medium', 'Fast', 'Very Fast', 'Ultra Fast'];
const ACCURACIES = ['Decent', 'Good', 'High'];
export const RATING_STEPS = 5;

export interface ModelRating {
  name: string;
  word: string;
  value: number;
}

/** Places of a model on the scales. A model has only the ratings that the backend gave it. */
export function modelRatings(speed?: string, accuracy?: string): ModelRating[] {
  const rate = (name: string, scale: string[], text = ''): ModelRating[] => {
    // Parakeet adds its version, as in "Fast (v2)"
    const word = text.replace(/ \(.*\)$/, '');
    const index = scale.indexOf(word);
    return index >= 0 ? [{ name, word, value: RATING_STEPS - scale.length + index + 1 }] : [];
  };
  return [...rate('Speed', SPEEDS, speed), ...rate('Accuracy', ACCURACIES, accuracy)];
}

export function formatModelSize(sizeMb: number): string {
  return sizeMb >= 1000 ? `${(sizeMb / 1000).toFixed(1)} GB` : `${Math.round(sizeMb)} MB`;
}

