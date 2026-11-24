// The phone header (< 480 px): the language and the wallet fold into menus.
const NARROW = '(max-width: 479px)';

const mq = typeof window !== 'undefined' ? window.matchMedia(NARROW) : null;
export const screen = $state({ narrow: mq?.matches ?? false });
mq?.addEventListener('change', (e) => (screen.narrow = e.matches));
