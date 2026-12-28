import type { Ref } from "react";
import { Field } from "./field";
import { Input } from "./input";

type Props = {
  /** The sentence around the number: "The link works for", "days". */
  before: string;
  after: string;
  /** What the field is called for who does not see the sentence: "How many days it works". */
  name: string;
  error?: string;
  value: string;
  onValueChange: (value: string) => void;
  ref?: Ref<HTMLDivElement>;
};

/** A whole number from 1 to `most` that somebody typed. 0 for all else. */
export const numberIn = (typed: string, most: number) => { const n = /^\d{1,4}$/.test(typed.trim()) ? Number(typed) : 0; return n <= most ? n : 0; };
/** What is wrong with it, when something is. */
export const notANumber = (typed: string, most: number) => (numberIn(typed, most) ? undefined : `Enter a number from 1 to ${most}.`);

/** A number to fill in, in the middle of a sentence. What one types takes the place of the number that is there. */
export const NumberLine = ({ before, after, name, error, value, onValueChange, ref }: Props) => (
  <Field error={error}>
    <div ref={ref} className="scroll-m-4 text-sm">
      {before}
      <Input aria-label={name} inputMode="numeric" autoComplete="off" value={value} onValueChange={onValueChange} onFocus={(event) => event.currentTarget.select()} className="mx-2 inline-flex w-14 align-middle" />
      {after}
    </div>
  </Field>
);
