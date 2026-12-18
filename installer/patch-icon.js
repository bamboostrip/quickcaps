const fs = require('fs');
const p = 'QuickCaps.nsi';
let s = fs.readFileSync(p, 'utf8');
let n = 0;

// 1) 安装器自己的图标
if (!s.includes('MUI_ICON')) {
  s = s.replace(
    '!define MUI_ABORTWARNING',
    [
      '!define MUI_ABORTWARNING',
      '!define MUI_ICON "icons\\QuickCaps.ico"',
      '!define MUI_UNICON "icons\\QuickCaps.ico"',
      'Icon "icons\\QuickCaps.ico"',
      'UninstallIcon "icons\\QuickCaps.ico"',
    ].join('\n')
  );
  n++;
}

// 2) 把 ico 装进安装目录
const fileAnchor = '  File "..\\target\\release\\${APP_UI_EXE}"\n  File "使用说明.txt"';
if (s.includes(fileAnchor) && !s.includes('File "icons\\QuickCaps.ico"')) {
  s = s.replace(fileAnchor, fileAnchor + '\n  File "icons\\QuickCaps.ico"');
  n++;
}

// 3) 快捷方式图标指向 ico
const smOld = 'CreateShortCut "$SMPROGRAMS\\${APP_NAME}\\${APP_NAME}.lnk" "$INSTDIR\\${APP_EXE}" "" "$INSTDIR\\${APP_EXE}" 0';
const smNew = 'CreateShortCut "$SMPROGRAMS\\${APP_NAME}\\${APP_NAME}.lnk" "$INSTDIR\\${APP_EXE}" "" "$INSTDIR\\QuickCaps.ico" 0';
if (s.includes(smOld)) {
  s = s.replace(smOld, smNew);
  n++;
}
const dkOld = 'CreateShortCut "$DESKTOP\\${APP_NAME}.lnk" "$INSTDIR\\${APP_EXE}" "" "$INSTDIR\\${APP_EXE}" 0';
const dkNew = 'CreateShortCut "$DESKTOP\\${APP_NAME}.lnk" "$INSTDIR\\${APP_EXE}" "" "$INSTDIR\\QuickCaps.ico" 0';
if (s.includes(dkOld)) {
  s = s.replace(dkOld, dkNew);
  n++;
}

// 4) 卸载时删除 ico
const delAnchor = '  Delete "$INSTDIR\\使用说明.txt"';
if (s.includes(delAnchor) && !s.includes('Delete "$INSTDIR\\QuickCaps.ico"')) {
  s = s.replace(delAnchor, delAnchor + '\n  Delete "$INSTDIR\\QuickCaps.ico"');
  n++;
}


fs.writeFileSync(p, s);
console.log('nsi edits =', n);
