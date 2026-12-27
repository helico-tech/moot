# A bot cannot be edited or deactivated in the app

**Found in** M5-06. **Pick up with** whichever of M5-02 and M4-01 comes last into the milestone.

Settings, Bots (ui.md, 5.13) has the cards, the tokens and "New bot". The ⋯ of a card is not there: when it was built,
`user.update` (M4-01), the upload of a picture (M3-01) and `user.deactivate` (M5-02) were not.

**Do:** Give `Card` an `actions` prop, and in `features/settings/Bots.tsx` a menu with Edit (Name, Handle, Picture) and
Deactivate, with the words of ui.md, section 8. A bot that is deactivated leaves the page, and is under "Deactivated" in People.
