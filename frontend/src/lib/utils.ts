import { clsx, type ClassValue } from "clsx"
import { extendTailwindMerge } from "tailwind-merge"

// The names that tailwind.config.js adds. Without them `text-ctl` counts as a color and removes the real one.
const twMerge = extendTailwindMerge({
  extend: {
    theme: { text: ["2xs", "ctl"], radius: ["card"], shadow: ["glass", "float"] },
  },
})

export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs))
}

/** Tauri rejects with a string, everything else throws an Error */
export const errorText = (error: unknown) => (error instanceof Error ? error.message : String(error))

/** For what CSS does not move. globals.css has the rule for the rest. */
export const isMotionReduced = () => window.matchMedia('(prefers-reduced-motion: reduce)').matches

/**
 * Detects if an error message indicates that Ollama is not installed or not running
 * @param errorMessage - The error message to check
 * @returns true if the error indicates Ollama is not installed/running
 */
export function isOllamaNotInstalledError(errorMessage: string): boolean {
  if (!errorMessage) return false;

  const lowerError = errorMessage.toLowerCase();

  // Check for common patterns that indicate Ollama is not installed or not running
  const patterns = [
    'cannot connect',
    'connection refused',
    'cli not found',
    'not in path',
    'ollama cli not found',
    'not found or not in path',
    'please check if the server is running',
    'please check if the ollama server is running',
    'econnrefused',
  ];

  return patterns.some(pattern => lowerError.includes(pattern));
}
