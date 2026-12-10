import {
  startWidgetResizeDragging,
  type WidgetResizeDirection,
} from "../../services/tauriBridge";

const RESIZE_HANDLES: ReadonlyArray<{
  dir: WidgetResizeDirection;
  className: string;
}> = [
  { dir: "North", className: "top-0 left-2.5 right-2.5 h-1.5 cursor-ns-resize" },
  { dir: "South", className: "bottom-0 left-2.5 right-2.5 h-1.5 cursor-ns-resize" },
  { dir: "West", className: "left-0 top-2.5 bottom-2.5 w-1.5 cursor-ew-resize" },
  { dir: "East", className: "right-0 top-2.5 bottom-2.5 w-1.5 cursor-ew-resize" },
  { dir: "NorthWest", className: "top-0 left-0 h-2.5 w-2.5 cursor-nwse-resize" },
  { dir: "NorthEast", className: "top-0 right-0 h-2.5 w-2.5 cursor-nesw-resize" },
  { dir: "SouthWest", className: "bottom-0 left-0 h-2.5 w-2.5 cursor-nesw-resize" },
  { dir: "SouthEast", className: "bottom-0 right-0 h-3 w-3 cursor-nwse-resize" },
];

export function WidgetResizeHandles() {
  return (
    <>
      {RESIZE_HANDLES.map((handle) => (
        <div
          key={handle.dir}
          data-testid={`widget-resize-${handle.dir}`}
          onMouseDown={(e) => {
            if (e.button !== 0) return;
            e.preventDefault();
            e.stopPropagation();
            void startWidgetResizeDragging(handle.dir);
          }}
          className={`fixed z-50 ${handle.className}`}
        />
      ))}
    </>
  );
}
