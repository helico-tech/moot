import { PasswordFieldPreview as Base } from "@base-ui/react/password-field";
import { cn } from "@/lib/utils";
import { IconButton } from "./icon-button";
import { frame, line, Suffix } from "./input";

type Props = Omit<Base.Input.Props, "className" | "size"> & {
  size?: "md" | "lg";
  disabled?: boolean;
  /** `current-password` to sign in, `new-password` where one is chosen: password managers go by it. */
  autoComplete: "current-password" | "new-password";
  className?: string;
};

/** A password, with an eye to read it by. It hides again when the form is sent. */
export function PasswordInput({ size = "md", disabled, className, ...props }: Props) {
  return (
    <Base.Root disabled={disabled}>
      <div data-slot="password-input" className={cn(frame.base, frame[size], className)}>
        {/* Edge has an eye of its own. Base UI hides it with a <style>, which our policy refuses. */}
        <Base.Input className={cn(line.base, line[size], "[&::-ms-reveal]:hidden")} {...props} />
        <Suffix size={size}>
          <Base.Toggle
            render={({ "aria-pressed": _, ...toggle }, { revealed, disabled }) => (
              <IconButton {...toggle} inert={disabled} icon={revealed ? "eye-off" : "eye"} label={revealed ? "Hide password" : "Show password"} size="sm" />
            )}
          />
        </Suffix>
      </div>
    </Base.Root>
  );
}
