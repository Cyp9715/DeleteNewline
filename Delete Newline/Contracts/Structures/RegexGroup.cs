namespace Delete_Newline.Contracts.Structures;

// Persistent identity is independent of list order, renames and UI language.
public sealed record RegexGroup(Guid Id, string Name);
