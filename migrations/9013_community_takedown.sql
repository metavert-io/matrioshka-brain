-- Community edition: taking down a post that is still being sent. A post is
-- `sending` from the moment its slot is claimed until the channel answers
-- (up to 20 s), without the channel's id yet. The owner's take-down in that
-- time is recorded here, the post marked `remove_failed` with why; when the
-- channel answers, a post that went out is deleted at once (and one that
-- didn't is marked removed). A post cut off while sending (the brain
-- restarted) keeps saying it may have gone out.
ALTER TABLE community_posts ADD COLUMN remove_requested_at timestamptz;
