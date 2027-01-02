# F6 twice did not go to a new toast, in WebKit on GitHub

`overlays.spec.ts`, "F6 goes to the button of the newest toast, and back", failed twice in the repeated runs on the Worker: the focus was not on Undo while the toast was there.

**Explained on 2 January 2027** by the trail in the report of the third time: Enter at 706 ms, F6 at 711 ms, and no toast in the page yet. The test pressed
faster than the toast came. In the container the toast comes 4 to 78 ms after Enter. Nobody presses F6 for something that they have not seen, so the test now waits until Undo is
visible. F6 without a toast goes to the next area, as it should.
