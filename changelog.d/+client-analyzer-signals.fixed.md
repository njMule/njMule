**Score clients by their behaviour** now counts everything it says it does. So far it knew only of
early re-asks, source requests and failed uploads; now also of:
- false claims: asking for a file the client has whole, or losing over UDP a file it had;
- corrupt data, slots that send nothing, chat spam and sources never told in return;
- what a client sent you, while it still has parts you need, with more weight for whole and rare files.
