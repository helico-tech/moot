import { Button } from "@base-ui/react/button";

type Props = Omit<Button.Props, "className" | "disabled" | "focusableWhenDisabled"> & { /** Its work is under way, and presses do nothing. */ loading?: boolean };

/** A button in a line of text: it looks like a link there, and does something. */
export const TextButton = ({ loading = false, ...props }: Props) => (
  <Button data-slot="inline-button" disabled={loading} focusableWhenDisabled aria-busy={loading || undefined} className="flex min-h-6 items-center rounded-sm text-link underline underline-offset-2 max-sm:min-h-11" {...props} />
);
