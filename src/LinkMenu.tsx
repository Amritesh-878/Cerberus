import { type PickedLink, webAddress } from "./links";
import { Menu, MenuItem, MenuLine } from "./ui/Menu";
import { Note } from "./ui/Form";

/** The menu of a link right-clicked in a terminal, headed by where the link really goes. */
export function LinkMenu(props: {
  link: PickedLink;
  onCopy: (url: string) => void;
  onOpen: (url: string) => void;
  onDismiss: () => void;
}) {
  const address = () => webAddress(props.link.url) ?? props.link.url;
  return (
    <Menu
      label="Link menu"
      anchor={{
        left: props.link.x,
        right: props.link.x,
        top: props.link.y,
        bottom: props.link.y,
      }}
      class="tab-menu"
      // Resizing moves the text the menu points at.
      closeOnResize
      focusStays
      onClose={() => {
        props.onDismiss();
      }}
    >
      <Note class="menu-note-line link-address" title={address()}>
        {address()}
      </Note>
      <MenuLine />
      <MenuItem
        onClick={() => {
          props.onCopy(props.link.url);
        }}
      >
        Copy link
      </MenuItem>
      <MenuItem
        onClick={() => {
          props.onOpen(props.link.url);
        }}
      >
        Open link
      </MenuItem>
    </Menu>
  );
}
