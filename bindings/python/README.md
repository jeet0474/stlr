# stlr (Python)

Read and write [STLR](https://github.com/jeet0474/stlr) videos. The wheel includes the STLR C library; nothing else
is needed.

```python
import stlr

with stlr.Decoder("video.stlr") as d:
    print(d.info, d.tracks)
    rgba = d.render(12.5)                       # the finished frame, width * height * 4 bytes

b = stlr.Builder(1920, 1080, fps=30)
b.scene(0, 5)
b.picture("slide1.png", 0, 0, 1920, 1080)
b.scene(5, 9)
b.picture("photo.jpg", 0, 0, 1920, 1080, fi=0.5, crop1=(0.2, 0.2, 0.6, 0.6), ease="inout")
b.track("voice.m4a", lang="en", default=True)
b.write("out.stlr")
```

More in [docs/USAGE.md](https://github.com/jeet0474/stlr/blob/main/docs/USAGE.md).
