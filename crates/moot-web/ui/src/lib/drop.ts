import { type RefObject, useEffect, useEffectEvent, useState } from "react";

const FILES = "Files";

/** Those of a drop, or of what is pasted. A folder looks like a file there, and cannot be read as one. */
export function filesOf({ items, files }: DataTransfer) {
  const folders = [...items].filter((item) => item.kind === "file").map((item) => item.webkitGetAsEntry?.()?.isDirectory ?? false);
  return { files: [...files].filter((_, i) => !folders[i]), folders: folders.includes(true) };
}

/** Whether what is pasted is meant as files. Office puts a picture of the text beside it, and the Finder the name of the file. */
export function pastesFiles(data: DataTransfer) {
  const names = [...data.files].map(({ name }) => name), lines = data.getData("text/plain").split(/[\r\n]+/).filter(Boolean);
  return names.length > 0 && lines.every((line) => names.some((name) => line.endsWith(name)));
}

/** Takes files that somebody lets go of over the page or the pane that `inside` is in, and says whether they hold them over it now. Beside it they do nothing: the browser would leave the app to show them. */
export function useFileDrop(inside: RefObject<Element | null>, on: boolean, take: (data: DataTransfer) => void) {
  const [over, setOver] = useState(false);
  const drag = useEffectEvent((event: DragEvent) => {
    const { dataTransfer: data, target, type } = event;
    if (!data?.types.includes(FILES)) return;
    const here = on && !!inside.current?.closest("main, aside")?.contains(target as Node);
    if (type === "dragenter") setOver(here);
    else {
      // One listens for the channel, and one for its thread.
      if (here) data.dropEffect = "copy";
      else if (!event.defaultPrevented) data.dropEffect = "none";
      event.preventDefault();
    }
    if (type !== "drop") return;
    setOver(false);
    if (here) take(data);
  });
  useEffect(() => {
    let last: EventTarget | null = null; // the browser says first what is entered, and then what is left
    const enter = (event: DragEvent) => { last = event.target; drag(event); }, leave = ({ target }: DragEvent) => { if (target === last) setOver(false); };
    const all = [["dragenter", enter], ["dragover", drag], ["drop", drag], ["dragleave", leave]] as const;
    for (const [type, run] of all) window.addEventListener(type, run);
    return () => { for (const [type, run] of all) window.removeEventListener(type, run); };
  }, []);
  return on && over;
}
