type Shortcut = { keys: string[]; does: string };

/** Every key that does something by itself, by the place where it does (ui.md, section 7): what the dialog "Keyboard shortcuts" shows. A key joins with what it is for. */
export const SHORTCUTS: { where: string; list: Shortcut[] }[] = [
  {
    where: "Everywhere",
    list: [
      { keys: ["Mod+K"], does: "Jump to a conversation or an action" },
      { keys: ["Mod+Shift+K"], does: "New message" },
      { keys: ["Mod+F"], does: "Search messages" },
      { keys: ["Alt+Up", "Alt+Down"], does: "Previous, next conversation" },
      { keys: ["Alt+Shift+Up", "Alt+Shift+Down"], does: "Previous, next unread conversation" },
      { keys: ["F6", "Shift+F6"], does: "Next, previous area" },
      { keys: ["Esc"], does: "Close, or go to the newest message" },
      { keys: ["Mod+/"], does: "Keyboard shortcuts" },
    ],
  },
  {
    where: "In the message box",
    list: [
      { keys: ["Enter"], does: "Send" },
      { keys: ["Shift+Enter"], does: "New line" },
      { keys: ["Mod+B"], does: "Bold" },
      { keys: ["Mod+I"], does: "Italic" },
      { keys: ["Up"], does: "Edit your last message (empty box)" },
    ],
  },
  {
    where: "On a message",
    list: [
      { keys: ["Up", "Down"], does: "Previous, next message" },
      { keys: ["E"], does: "Edit" },
      { keys: ["R"], does: "React" },
      { keys: ["T"], does: "Reply in thread" },
      { keys: ["Delete"], does: "Delete" },
    ],
  },
];
