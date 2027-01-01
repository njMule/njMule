Uploads to clients that njMule calls are no longer held back by a fixed send buffer of 64 KiB, which
kept a connection with 50 ms of delay below 3 MB/s. The system sizes the buffer again; where it does
not, njMule grows it step by step, up to 8 MiB, while it slows a fast upload down.
