import CardCreationControls from "./CardCreationControls";
import TopbarMenuSheet from "./TopbarMenuSheet";

export default function TopbarUtilityControls({
  playerNames,
  setPlayerNames,
  startingLife,
  setStartingLife,
  onReset,
  onRefresh,
  onToggleLog,
  onOpenPuzzleSetup,
  onOpenLobby,
  onGenerateRandomGame,
  puzzleSetupMode = false,
  onAddCardNotice,
  showBrand = false,
  menuFirst = false,
  brandMenu = false,
}) {
  const menu = (
    <TopbarMenuSheet
      playerNames={playerNames}
      setPlayerNames={setPlayerNames}
      startingLife={startingLife}
      setStartingLife={setStartingLife}
      onReset={onReset}
      onRefresh={onRefresh}
      onToggleLog={onToggleLog}
      onOpenPuzzleSetup={onOpenPuzzleSetup}
      onOpenLobby={onOpenLobby}
      onGenerateRandomGame={onGenerateRandomGame}
      puzzleSetupMode={puzzleSetupMode}
      onAddCardNotice={onAddCardNotice}
      triggerIcon={brandMenu ? "brand" : "menu"}
    />
  );
  if (brandMenu) {
    return (
      <div className="topbar-minor-controls topbar-minor-controls--utility topbar-minor-controls--brand-menu">
        {menu}
        <CardCreationControls iconTrigger onAddCardNotice={onAddCardNotice} />
      </div>
    );
  }
  return (
    <div className="topbar-minor-controls topbar-minor-controls--utility">
      {menuFirst ? menu : null}
      {showBrand ? (
        <h1 className="toolbar-brand topbar-brand m-0 whitespace-nowrap font-bold">Ironsmith</h1>
      ) : null}
      {!menuFirst ? menu : null}
    </div>
  );
}
