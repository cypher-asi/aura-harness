### A member's card opens on its code, underlined

##### Changed

- In a channel's MEMBERS, in the terminal and the desktop app, a member's card now opens when the pointer is on its code at the right end of its row (`RUS433`), not on its name. The code is underlined in its own gray while the pointer is on it, as an agent code in the chat is; the name and the row under it light the row without opening the card. The hover target is `HoverTarget::ChannelMemberCode`, found from the same cells the row draws (`AgentRowEnd::code_columns`, `AgentRowEnd::code_spans`).
