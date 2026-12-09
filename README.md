# Wox.Plugin.HackerNews

Browse [Hacker News](https://news.ycombinator.com) stories from Wox (Rust WASM plugin). Data comes from hnrss.org with hn.algolia.com as a fallback; results are cached for 90 seconds.

## Usage

- `hn` - front page (or the default topic from settings)
- `hn <keyword>` - filter the default topic by keyword
- `hn ask|show|best|newest|active|jobs|launches|polls|classic|bestcomments|newcomments|whoishiring [keyword]`
- `hn topics [filter]` - browse all 15 topics

Actions: open article, open comments, copy title / URL / comments URL.

## Settings

- Default topic
- Story count (1-60, default 30)

## Build

```
make test
make package
```
