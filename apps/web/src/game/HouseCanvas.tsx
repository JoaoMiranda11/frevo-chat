import { useEffect, useRef } from 'react';
import { Application, Container, Graphics, Text } from 'pixi.js';

export interface Avatar {
  user_id: string;
  handle: string;
  display_name: string;
  avatar_url: string;
  x: number;
  y: number;
}

interface HouseCanvasProps {
  width: number;
  height: number;
  avatars: Avatar[];
  myUserId: string;
  onTileClick: (x: number, y: number) => void;
}

const TILE_W = 64;
const TILE_H = 32;

function gridToIso(x: number, y: number, originX: number, originY: number) {
  return {
    sx: originX + (x - y) * (TILE_W / 2),
    sy: originY + (x + y) * (TILE_H / 2),
  };
}

function isoToGrid(sx: number, sy: number, originX: number, originY: number) {
  const dx = sx - originX;
  const dy = sy - originY;
  const gx = Math.floor((dx / (TILE_W / 2) + dy / (TILE_H / 2)) / 2);
  const gy = Math.floor((dy / (TILE_H / 2) - dx / (TILE_W / 2)) / 2);
  return { x: gx, y: gy };
}

export function HouseCanvas({
  width,
  height,
  avatars,
  myUserId,
  onTileClick,
}: HouseCanvasProps) {
  const hostRef = useRef<HTMLDivElement | null>(null);
  const avatarsRef = useRef<Avatar[]>(avatars);
  const onTileClickRef = useRef(onTileClick);
  const avatarLayerRef = useRef<Container | null>(null);
  const originRef = useRef({ x: 0, y: 0 });

  avatarsRef.current = avatars;
  onTileClickRef.current = onTileClick;

  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;

    let destroyed = false;
    const app = new Application();

    const drawAvatars = () => {
      const layer = avatarLayerRef.current;
      if (!layer) return;
      layer.removeChildren();
      const { x: ox, y: oy } = originRef.current;

      for (const av of avatarsRef.current) {
        const { sx, sy } = gridToIso(av.x, av.y, ox, oy);
        const node = new Container();
        node.x = sx;
        node.y = sy + TILE_H / 2;

        const isMe = av.user_id === myUserId;
        const body = new Graphics()
          .circle(0, -14, 12)
          .fill(isMe ? 0x6c8cff : 0xf4a261)
          .stroke({ width: 2, color: 0xffffff });
        node.addChild(body);

        const label = new Text({
          text: `@${av.handle}`,
          style: {
            fill: 0xf2f4f8,
            fontSize: 12,
            fontFamily: 'Inter, system-ui, sans-serif',
          },
        });
        label.anchor.set(0.5, 1);
        label.y = -30;
        node.addChild(label);

        layer.addChild(node);
      }
    };

    void (async () => {
      await app.init({
        background: '#14161b',
        resizeTo: host,
        antialias: true,
      });
      if (destroyed) {
        app.destroy(true);
        return;
      }

      host.innerHTML = '';
      host.appendChild(app.canvas);

      const floorLayer = new Container();
      const avatarLayer = new Container();
      avatarLayerRef.current = avatarLayer;
      app.stage.addChild(floorLayer, avatarLayer);

      const renderFloor = () => {
        floorLayer.removeChildren();
        const originX = app.screen.width / 2;
        const originY = Math.max(80, (app.screen.height - (width + height) * (TILE_H / 2)) / 2);
        originRef.current = { x: originX, y: originY };

        const g = new Graphics();
        for (let y = 0; y < height; y++) {
          for (let x = 0; x < width; x++) {
            const { sx, sy } = gridToIso(x, y, originX, originY);
            const shade = (x + y) % 2 === 0 ? 0x222631 : 0x262b38;
            g.poly([
              sx, sy,
              sx + TILE_W / 2, sy + TILE_H / 2,
              sx, sy + TILE_H,
              sx - TILE_W / 2, sy + TILE_H / 2,
            ])
              .fill(shade)
              .stroke({ width: 1, color: 0x313847 });
          }
        }
        floorLayer.addChild(g);
        drawAvatars();
      };

      renderFloor();
      app.renderer.on('resize', renderFloor);

      app.stage.eventMode = 'static';
      app.stage.hitArea = app.screen;
      app.stage.on('pointerdown', (e) => {
        const pos = e.global;
        const { x, y } = isoToGrid(pos.x, pos.y, originRef.current.x, originRef.current.y);
        if (x >= 0 && x < width && y >= 0 && y < height) {
          onTileClickRef.current(x, y);
        }
      });
    })();

    return () => {
      destroyed = true;
      avatarLayerRef.current = null;
      if (app.renderer) {
        app.destroy(true);
      }
    };
  }, [width, height, myUserId]);

  // Redesenha avatares sempre que a lista mudar
  useEffect(() => {
    const layer = avatarLayerRef.current;
    if (!layer) return;
    layer.removeChildren();
    const { x: ox, y: oy } = originRef.current;

    for (const av of avatars) {
      const { sx, sy } = gridToIso(av.x, av.y, ox, oy);
      const node = new Container();
      node.x = sx;
      node.y = sy + TILE_H / 2;

      const isMe = av.user_id === myUserId;
      const body = new Graphics()
        .circle(0, -14, 12)
        .fill(isMe ? 0x6c8cff : 0xf4a261)
        .stroke({ width: 2, color: 0xffffff });
      node.addChild(body);

      const label = new Text({
        text: `@${av.handle}`,
        style: {
          fill: 0xf2f4f8,
          fontSize: 12,
          fontFamily: 'Inter, system-ui, sans-serif',
        },
      });
      label.anchor.set(0.5, 1);
      label.y = -30;
      node.addChild(label);

      layer.addChild(node);
    }
  }, [avatars, myUserId]);

  return <div ref={hostRef} style={{ width: '100%', height: '100%' }} />;
}
