import { browser } from 'wxt/browser';

export default defineContentScript({
  matches: ['http://*/*', 'https://*/*'],
  runAt: 'document_start',
  allFrames: true,
  main() {
    const notifyBypass = () => {
      try {
        void Promise.resolve(
          browser.runtime.sendMessage({
            type: 'SET_ALT_BYPASS',
            durationMs: 8000,
          }),
        ).catch(() => {
          // Ignore if extension context was reloaded
        });
      } catch {
        // Ignore if extension context was reloaded
      }
    };

    window.addEventListener(
      'pointerdown',
      (e) => {
        if (e.altKey) notifyBypass();
      },
      { capture: true, passive: true },
    );

    window.addEventListener(
      'click',
      (e) => {
        if (e.altKey) notifyBypass();
      },
      { capture: true, passive: true },
    );
  },
});
