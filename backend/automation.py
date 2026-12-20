"""Local YouTube Channel Automation watchlist (RSS + yt-dlp flat-playlist fallback)."""

from __future__ import annotations

import re
import time
import uuid
import xml.etree.ElementTree as ET
from typing import Any

import httpx

from backend.ingest import _base_ydl_opts
from backend.models import ChannelRecord, load_channels, save_channels


def _extract_channel_id(url: str) -> str:
    m = re.search(r"channel/(UC[\w-]+)", url)
    if m:
        return m.group(1)
    return ""


def _resolve_channel_meta(url: str) -> tuple[str, str, str]:
    """Return (name, channel_id, feed_url)."""
    cid = _extract_channel_id(url)
    if cid:
        feed = f"https://www.youtube.com/feeds/videos.xml?channel_id={cid}"
        try:
            resp = httpx.get(feed, timeout=10.0, follow_redirects=True)
            if resp.status_code == 200:
                root = ET.fromstring(resp.text)
                ns = {"atom": "http://www.w3.org/2005/Atom"}
                title = root.findtext("atom:title", default="", namespaces=ns)
                if title:
                    return title, cid, feed
        except Exception:
            pass
        return f"Channel {cid[:10]}", cid, feed

    # Fallback: use yt-dlp flat metadata on channel URL
    try:
        import yt_dlp

        opts = {
            **_base_ydl_opts(),
            "quiet": True,
            "no_warnings": True,
            "extract_flat": True,
            "playlistend": 3,
        }
        with yt_dlp.YoutubeDL(opts) as ydl:
            info = ydl.extract_info(url, download=False)
            name = info.get("channel") or info.get("uploader") or info.get("title") or url
            cid = info.get("channel_id") or _extract_channel_id(info.get("channel_url") or "")
            feed = f"https://www.youtube.com/feeds/videos.xml?channel_id={cid}" if cid else ""
            return str(name), str(cid), feed
    except Exception:
        name = url.rstrip("/").split("/")[-1] or "YouTube Channel"
        return name, "", ""


def fetch_latest_videos(channel: ChannelRecord, limit: int = 5) -> list[dict[str, Any]]:
    videos: list[dict[str, Any]] = []
    if channel.feed_url:
        try:
            resp = httpx.get(channel.feed_url, timeout=10.0, follow_redirects=True)
            if resp.status_code == 200:
                root = ET.fromstring(resp.text)
                ns = {
                    "atom": "http://www.w3.org/2005/Atom",
                    "yt": "http://www.youtube.com/xml/schemas/2015",
                }
                for entry in root.findall("atom:entry", ns)[:limit]:
                    vid = entry.findtext("yt:videoId", default="", namespaces=ns)
                    title = entry.findtext("atom:title", default="Untitled", namespaces=ns)
                    pub = entry.findtext("atom:published", default="", namespaces=ns)
                    link_el = entry.find("atom:link", ns)
                    href = link_el.attrib.get("href") if link_el is not None else f"https://www.youtube.com/watch?v={vid}"
                    videos.append(
                        {
                            "video_id": vid,
                            "title": title,
                            "url": href,
                            "published": pub,
                            "thumbnail": f"https://i.ytimg.com/vi/{vid}/hqdefault.jpg" if vid else "",
                        }
                    )
                if videos:
                    return videos
        except Exception:
            pass

    # Fallback via yt-dlp flat-playlist
    try:
        import yt_dlp

        target_url = channel.url.rstrip("/")
        if "youtube.com/@" in target_url and not target_url.endswith("/videos"):
            target_url += "/videos"
        opts = {
            **_base_ydl_opts(),
            "quiet": True,
            "no_warnings": True,
            "extract_flat": True,
            "playlistend": limit,
        }
        with yt_dlp.YoutubeDL(opts) as ydl:
            info = ydl.extract_info(target_url, download=False)
            for ent in (info.get("entries") or [])[:limit]:
                vid = ent.get("id") or ""
                href = ent.get("url") or f"https://www.youtube.com/watch?v={vid}"
                if not href.startswith("http"):
                    href = f"https://www.youtube.com/watch?v={vid}"
                videos.append(
                    {
                        "video_id": vid,
                        "title": ent.get("title") or "Untitled",
                        "url": href,
                        "published": ent.get("upload_date") or "",
                        "thumbnail": f"https://i.ytimg.com/vi/{vid}/hqdefault.jpg" if vid else "",
                    }
                )
    except Exception:
        pass
    return videos


def add_channel(
    url: str,
    min_viral_score: int = 75,
    preferred_length: str = "medium",
    video_mode: str = "talking",
    template: str = "hormozi",
) -> ChannelRecord:
    name, _cid, feed_url = _resolve_channel_meta(url)
    rec = ChannelRecord(
        channel_id=uuid.uuid4().hex[:10],
        name=name,
        url=url,
        feed_url=feed_url,
        min_viral_score=min_viral_score,
        preferred_length=preferred_length,  # type: ignore[arg-type]
        video_mode=video_mode,  # type: ignore[arg-type]
        template=template,  # type: ignore[arg-type]
    )
    rec.latest_videos = fetch_latest_videos(rec, limit=5)
    rec.last_checked = time.time()

    channels = load_channels()
    channels.insert(0, rec)
    save_channels(channels)
    return rec


def check_channel(channel_id: str) -> ChannelRecord | None:
    channels = load_channels()
    for ch in channels:
        if ch.channel_id == channel_id:
            if not ch.feed_url:
                name, _, feed = _resolve_channel_meta(ch.url)
                if name:
                    ch.name = name
                ch.feed_url = feed
            ch.latest_videos = fetch_latest_videos(ch, limit=5)
            ch.last_checked = time.time()
            save_channels(channels)
            return ch
    return None


def remove_channel(channel_id: str) -> bool:
    channels = load_channels()
    kept = [c for c in channels if c.channel_id != channel_id]
    if len(kept) == len(channels):
        return False
    save_channels(kept)
    return True
