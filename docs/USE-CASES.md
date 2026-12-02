# Use cases

STLR fits video that is made of **still pictures shown for a while, reused, and moved slowly**.

## Good fit

| Kind | Why it fits |
|---|---|
| Explainers with zoom and pan over diagrams | One picture, many moving shots: the largest gain (8× whole file in our tests) |
| Recorded lectures and narrated slides | Slides come back often; text stays pixel-sharp |
| Software tutorials | The same screens are revisited; small UI text stays exact |
| Storyboards, animatics, motion comics | Panels with slow camera moves |
| Video podcasts and audiograms | Hours of a few cards; the visual part is almost free |
| Product and social videos built from images | Fast cuts between a few product shots |
| Generated video (templates, code, AI pipelines) | The generator already has the pictures and the timeline; writing STLR skips rendering every frame |
| Low-bandwidth and offline learning | Smaller files, and pictures can be fetched once and cached |

## Weak fit

| Kind | Why |
|---|---|
| Photo slideshows where every photo appears once | Only right-sizing helps (about 2× on pictures) |
| Mostly-audio content against a well-tuned MP4 | The audio dominates the file size |

## Not a fit

- Camera footage, screen recordings with continuous motion, games, live video: use a video codec.

## Compatibility today

- Players and apps that do not support STLR yet can play an MP4 exported from the same file.
- Players that add STLR use the decoder library (see [Architecture](ARCHITECTURE.md)); the first planned integration
  is ffmpeg, which many players build on.
