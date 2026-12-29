# Fast Back during Forward could leave moot

Fixed for 0.10.0. In [the deployment check](https://github.com/helico-tech/moot/actions/runs/52495324293), the phone reached the conversation list, then went back once more to a blank page. The handler still had the previous history position until React drew the next page. It mistook an ordinary Back for the extra history step of a dismissed sheet.

The handler now records an accepted navigation immediately. The regression in `e2e/phone.spec.ts` holds drawing until both events arrive. It failed on the old binary. Both this test and the unchanged rapid-navigation test passed eight times each with the fix. This is separate from the [restored page timeout](restored-background.md).
