A web browser for [9front](https://9front.org) on amd64, in a window in rio. It is based on Mozilla's open
source code (Firefox ESR 153.9.0), and is **not officially associated with Mozilla or its products**.

**This is an experiment. Do not use it for anything sensitive**: there is no sandbox, all of its heap is
executable, and it does not update itself. It has only been tried in QEMU, not on real hardware.

On 9front, with the archive there:

    tar xzf burrow-amd64.tgz
    burrow/burrow https://9front.org

Missing are WebGL, printing, drag and drop, microphones and pictures in the clipboard. YouTube stops after about
half a minute.

`gh attestation verify burrow-amd64.tgz --repo akhramov/slippery-slop` tells whether GitHub built the archive
from this repository.
