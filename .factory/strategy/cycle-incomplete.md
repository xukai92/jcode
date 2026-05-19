# Cycle Incomplete

**Mode:** discover
**Reason:** respawn_cap_hit
**Planned:** 1
**Completed:** 0
**Next item that wasn't started:** eval_profile

## Details

discover.incomplete: no eval_profile.json

This file is written when the CEO completion guard gives up after hitting
the respawn cap or budget limit. The cycle can be resumed manually with:

```bash
factory ceo /path/to/project --headless
```
