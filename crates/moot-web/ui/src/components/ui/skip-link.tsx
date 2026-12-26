/** The first thing that Tab comes to, and seen only then: past the sidebar, right to what the page is about. */
export const SkipLink = ({ children, onSkip }: { children: string; onSkip: () => void }) => (
  <a
    href="#main"
    onClick={(event) => { event.preventDefault(); onSkip(); }}
    className="fixed top-2 left-2 z-70 rounded-md border bg-popover px-3 py-1.5 text-sm font-medium text-link shadow-md not-focus:sr-only"
  >
    {children}
  </a>
);
