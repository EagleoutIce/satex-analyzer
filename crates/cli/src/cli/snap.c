// Snapshots of an unmodified TeX engine (src/cli/snap.rs), loaded with LD_PRELOAD (Linux, glibc). Logs to
// $SX_SNAP_DIR/log: `R path meta` per read, `H path hash` (content before a write truncates a read file), `W path` per
// write, `O path pos` per open input at a pause. At a pause it forks a frozen holder, which forks a run per `resume`.
#define _GNU_SOURCE
#include <dirent.h>
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <signal.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/prctl.h>
#include <sys/syscall.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#define FDS 1024
#define READS 8192
static char dir[4096];
static long until;
static int logfd = -1, pauses;
static long every, since, millis, last;
static long work0;
static struct { char *path; int write; FILE *fp; long pos; int tex; } fds[FDS];
static char inherited[FDS];
static uint64_t read_set[READS];
static int reads;

static int looked(const char *path, int r);
static const char *named(const char *path);
static void pause_point(void);

// the library's own opens bypass its wrappers
static int raw(const char *path, int flags, mode_t mode) { return syscall(SYS_openat, AT_FDCWD, path, flags | O_CLOEXEC, mode); }

static uint64_t fnv(const void *p, size_t n, uint64_t h) {
  for (size_t i = 0; i < n; i++) h = (h ^ ((const unsigned char *)p)[i]) * 1099511628211ULL;
  return h;
}
#define FNV0 14695981039346656037ULL

static void say(const char *fmt, ...) {
  char line[8400];
  va_list ap;
  va_start(ap, fmt);
  int n = vsnprintf(line, sizeof line, fmt, ap);
  va_end(ap);
  if (logfd >= 0 && n > 0 && n < (int)sizeof line) (void)!write(logfd, line, n);
}

static int event(const char *fmt, ...) {
  char line[256], path[4200];
  va_list ap;
  va_start(ap, fmt);
  int n = vsnprintf(line, sizeof line, fmt, ap);
  va_end(ap);
  snprintf(path, sizeof path, "%s/ev", dir);
  int fd = raw(path, O_WRONLY | O_NONBLOCK, 0);
  if (fd < 0) return 0;
  int ok = write(fd, line, n) == n;
  close(fd);
  return ok;
}

__attribute__((constructor)) static void init(void) {
  const char *d = getenv("SX_SNAP_DIR"), *u = getenv("SX_SNAP_UNTIL");
  // the engine's children (shell escape) run without it
  unsetenv("LD_PRELOAD");
  if (!d || strlen(d) >= sizeof dir - 16) return;
  strcpy(dir, d);
  until = u ? atol(u) : 0;
  every = getenv("SX_SNAP_LINES") ? atol(getenv("SX_SNAP_LINES")) : 0;
  millis = getenv("SX_SNAP_MS") ? atol(getenv("SX_SNAP_MS")) : 0;
  // descriptors from the caller (a lock, a pipe): a holder must not keep them open for hours
  DIR *fds_dir = opendir("/proc/self/fd");
  for (struct dirent *e; fds_dir && (e = readdir(fds_dir));) {
    int fd = atoi(e->d_name);
    if (fd > 2 && fd < FDS && fd != dirfd(fds_dir)) inherited[fd] = 1;
  }
  if (fds_dir) closedir(fds_dir);
  char path[4200];
  snprintf(path, sizeof path, "%s/log", dir);
  logfd = raw(path, O_WRONLY | O_APPEND | O_CREAT, 0600);
}

static int regular(int fd) {
  struct stat st;
  return fstat(fd, &st) == 0 && S_ISREG(st.st_mode);
}

static int was_read(uint64_t h) {
  for (int i = 0; i < reads; i++)
    if (read_set[i] == h) return 1;
  return 0;
}

static uint64_t content(const char *path) {
  uint64_t h = FNV0;
  char buf[65536];
  int fd = raw(path, O_RDONLY, 0);
  ssize_t n;
  while (fd >= 0 && (n = read(fd, buf, sizeof buf)) > 0) h = fnv(buf, n, h);
  if (fd >= 0) close(fd);
  return h;
}

static const char *named(const char *path) { return path[0] == '.' && path[1] == '/' ? path + 2 : path; }

// A file read before is logged with its content before a write changes it.
static void before(const char *path, int write) {
  if (logfd < 0 || !write) return;
  path = named(path);
  uint64_t h = fnv(path, strlen(path), FNV0);
  struct stat st;
  if (was_read(h) && stat(path, &st) == 0 && S_ISREG(st.st_mode)) say("H\t%s\t%016llx\n", path, (unsigned long long)content(path));
}

static void opened_as(const char *kind, const char *path, int fd) {
  struct stat st;
  fstat(fd, &st);
  say("%s\t%s\t%llu %llu %lld %lld.%09ld %lld.%09ld\t%d\n", kind, path, (unsigned long long)st.st_dev,
      (unsigned long long)st.st_ino, (long long)st.st_size, (long long)st.st_mtim.tv_sec, st.st_mtim.tv_nsec,
      (long long)st.st_ctim.tv_sec, st.st_ctim.tv_nsec, fd);
}

static void after(int fd, const char *path, int write, FILE *fp) {
  if (logfd < 0 || fd < 0 || fd >= FDS || fd == logfd || !strncmp(path, "/proc/", 6) || !regular(fd)) return;
  path = named(path);
  free(fds[fd].path);
  fds[fd].path = strdup(path);
  fds[fd].write = write;
  fds[fd].fp = fp;
  fds[fd].tex = 0;
  if (write) {
    say("W\t%s\t%d\n", path, fd);
    return;
  }
  if (reads < READS) read_set[reads++] = fnv(path, strlen(path), FNV0);
  opened_as("R", path, fd);
  size_t n = strlen(path);
  fds[fd].tex = path[0] != '/' && n > 4 && !strcmp(path + n - 4, ".tex");
  if (fds[fd].tex && since) pause_point();
}

static long spent(void) {
  struct timespec t;
  clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &t);
  return t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

// Few lines may take long, so CPU time counts too.
static int counted(FILE *f, int c) {
  int fd = c == '\n' && f ? fileno(f) : -1;
  if (fd >= 0 && fd < FDS && fds[fd].path && fds[fd].tex && every && (++since >= every || (millis && spent() - last >= millis))) pause_point();
  return c;
}
#define GETC(name, real_name)                        \
  int name(FILE *f) {                                \
    static int (*real)(FILE *);                      \
    if (!real) real = dlsym(RTLD_NEXT, real_name);   \
    return counted(f, real(f));                      \
  }
GETC(getc, "getc")
GETC(fgetc, "fgetc")
GETC(_IO_getc, "getc")

static void forget(int fd) {
  if (fd >= 0 && fd < FDS && fds[fd].path) {
    free(fds[fd].path);
    fds[fd].path = NULL;
    fds[fd].tex = 0;
    fds[fd].fp = NULL;
  }
}

static int writes(int flags) { return (flags & O_ACCMODE) != O_RDONLY; }
static int fwrites(const char *mode) { return mode && (mode[0] != 'r' || strchr(mode, '+')); }

static void reopen(void) {
  for (int fd = 0; fd < FDS; fd++) {
    if (!fds[fd].path) continue;
    int now = syscall(SYS_openat, AT_FDCWD, fds[fd].path, fds[fd].write ? O_WRONLY | O_CREAT : O_RDONLY, 0666);
    if (now < 0) _exit(70);
    if (now != fd) {
      dup2(now, fd);
      close(now);
    }
    if (!fds[fd].write) opened_as("U", fds[fd].path, fd);
    if (fds[fd].fp && !fds[fd].write) {
      // stdio's read-ahead is of the old text
      fflush(fds[fd].fp);
      fseek(fds[fd].fp, fds[fd].pos, SEEK_SET);
      clearerr(fds[fd].fp);
    } else {
      lseek(fd, fds[fd].pos, SEEK_SET);
    }
  }
}

static void hold(int k, long w) {
  setsid();
  // once: in a run resumed from here the number is free, and a file TeX opens takes it
  for (int fd = 3; fd < FDS; fd++)
    if (inherited[fd]) {
      close(fd);
      inherited[fd] = 0;
    }
  char path[4200], name[16], engine[16] = {0};
  prctl(PR_GET_NAME, engine);
  snprintf(name, sizeof name, "satex-snap-%d", k);
  prctl(PR_SET_NAME, name);
  int oom = raw("/proc/self/oom_score_adj", O_WRONLY, 0);
  if (oom >= 0) {
    (void)!write(oom, "1000", 4);
    close(oom);
  }
  snprintf(path, sizeof path, "%s/cmd%d", dir, k);
  unlink(path);
  if (mkfifo(path, 0600) != 0) _exit(1);
  int cmd = raw(path, O_RDWR, 0);
  struct stat own;
  if (cmd < 0 || stat(dir, &own) != 0) _exit(1);
  for (;;) {
    struct pollfd p = {cmd, POLLIN, 0};
    int r = poll(&p, 1, 5000);
    struct stat st;
    // A folder made anew under the same name is another build's.
    if (stat(dir, &st) != 0 || st.st_ino != own.st_ino || st.st_dev != own.st_dev || (until && time(NULL) > until)) _exit(0);
    if (r <= 0) continue;
    char line[64];
    ssize_t n = read(cmd, line, sizeof line - 1);
    if (n <= 0) _exit(0);
    line[n] = 0;
    if (strncmp(line, "resume", 6) != 0) _exit(0);
    pid_t c = fork();
    if (c == 0) {
      close(cmd);
      work0 = w;
      last = 0;
      prctl(PR_SET_NAME, engine);
      reopen();
      return;
    }
    event("S %d %d\n", k, (int)c);
    int status = 0;
    while (c > 0 && waitpid(c, &status, 0) < 0) {}
    event("X %d %d\n", k, c < 0 ? 1 << 8 : status);
  }
}

static FILE *(*real_fopen)(const char *, const char *);
static FILE *(*real_fopen64)(const char *, const char *);

static void pause_point(void) {
  // set once a build did not answer in time: its late `go` must not end a later pause's wait
  static int unanswered;
  if (unanswered) return;
  int k = pauses++;
  last = spent();
  long w = work0 + last;
  since = 0;
  fflush(NULL);
  for (int fd = 0; fd < FDS; fd++) {
    if (!fds[fd].path) continue;
    fds[fd].pos = fds[fd].fp && !fds[fd].write ? ftell(fds[fd].fp) : lseek(fd, 0, SEEK_CUR);
    if (!fds[fd].write) say("O\t%s\t%ld\t%d\n", fds[fd].path, fds[fd].pos, fd);
  }
  pid_t h = fork();
  if (h == 0) {
    hold(k, w);
  } else if (h > 0) {
    say("P\t%d\t%d\t%ld\n", k, (int)h, w);
    char path[4200], go[8];
    snprintf(path, sizeof path, "%s/go", dir);
    // O_RDWR: with a write end of its own, the last pause's writer closing late does not end this wait (POLLHUP)
    int fd = raw(path, O_RDWR | O_NONBLOCK, 0);
    struct pollfd p = {fd, POLLIN, 0};
    unanswered = !(fd >= 0 && event("P %d %d\n", k, (int)h) && poll(&p, 1, 120000) > 0 && read(fd, go, sizeof go) > 0);
    if (fd >= 0) close(fd);
    // the engine goes on: what the build would copy now is not this pause's
    if (unanswered) kill(h, SIGKILL);
  }
}

// The PDF is written beside its name and takes it when closed: a viewer shows the last pass's until this one's is whole.
static char whole[4096], part[4110];
static int apart(const char *path, size_t n) {
  struct stat st;
  if (logfd < 0 || part[0] || n < 5 || n >= sizeof whole || strcmp(path + n - 4, ".pdf")) return 0;
  // a link, or a file TeX may not write, is left to TeX
  if (lstat(path, &st) == 0 ? !S_ISREG(st.st_mode) || st.st_nlink > 1 || faccessat(AT_FDCWD, path, W_OK, 0) : errno != ENOENT) return 0;
  strcpy(whole, path);
  snprintf(part, sizeof part, "%s.part", path);
  return 1;
}

static FILE *opened(FILE *(*real)(const char *, const char *), const char *path, const char *mode) {
  int w = fwrites(mode);
  size_t n = path ? strlen(path) : 0;
  // the first read too: a pass run again for a changed .aux then starts past the preamble
  static int read_aux;
  if (dir[0] && n > 4 && strcmp(path + n - 4, ".aux") == 0 && (w || !read_aux++)) pause_point();
  if (path) before(path, w);
  if (w && path && apart(path, n)) {
    FILE *f = real(part, mode);
    if (f) after(fileno(f), part, w, f);
    if (f) return f;
    part[0] = 0;
  }
  FILE *f = real(path, mode);
  if (f && path) after(fileno(f), path, w, f);
  if (!f && !w) looked(path, -1);
  return f;
}

FILE *fopen(const char *path, const char *mode) {
  if (!real_fopen) real_fopen = dlsym(RTLD_NEXT, "fopen");
  return opened(real_fopen, path, mode);
}

FILE *fopen64(const char *path, const char *mode) {
  if (!real_fopen64) real_fopen64 = dlsym(RTLD_NEXT, "fopen64");
  return opened(real_fopen64, path, mode);
}

static int opened_fd(int fd, const char *path, int flags) {
  if (fd >= 0 && path) after(fd, path, writes(flags), NULL);
  return fd;
}
#define OPEN(name, real_name)                                                    \
  int name(const char *path, int flags, ...) {                                   \
    static int (*real)(const char *, int, ...);                                  \
    if (!real) real = dlsym(RTLD_NEXT, real_name);                               \
    mode_t mode = 0;                                                             \
    if (flags & (O_CREAT | __O_TMPFILE)) {                                       \
      va_list ap;                                                                \
      va_start(ap, flags);                                                       \
      mode = va_arg(ap, mode_t);                                                 \
      va_end(ap);                                                                \
    }                                                                            \
    if (path) before(path, writes(flags));                                       \
    return opened_fd(real(path, flags, mode), path, flags);                      \
  }
OPEN(open, "open")
OPEN(open64, "open64")
int __open_2(const char *path, int flags) { return open(path, flags); }
int __open64_2(const char *path, int flags) { return open64(path, flags); }

int fclose(FILE *f) {
  static int (*real)(FILE *);
  if (!real) real = dlsym(RTLD_NEXT, "fclose");
  int fd = f ? fileno(f) : -1;
  int done = part[0] && fd >= 0 && fd < FDS && fds[fd].path && !strcmp(fds[fd].path, named(part));
  if (f) forget(fd);
  int r = real(f);
  if (done) {
    rename(part, whole);
    part[0] = 0;
  }
  return r;
}

int close(int fd) {
  static int (*real)(int);
  if (!real) real = dlsym(RTLD_NEXT, "close");
  forget(fd);
  return real(fd);
}

// web2c's recorder renames its `.fls` while writing it, and a resumed run reopens it by the new name
int rename(const char *from, const char *to) {
  static int (*real)(const char *, const char *);
  if (!real) real = dlsym(RTLD_NEXT, "rename");
  int r = real(from, to);
  if (r != 0 || logfd < 0) return r;
  from = named(from);
  to = named(to);
  say("N\t%s\t%s\n", from, to);
  for (int fd = 0; fd < FDS; fd++)
    if (fds[fd].path && !strcmp(fds[fd].path, from)) {
      free(fds[fd].path);
      fds[fd].path = strdup(to);
    }
  return r;
}

static int looked(const char *path, int r) {
  if (r != 0 && errno == ENOENT && logfd >= 0 && path && strncmp(path, "/proc/", 6)) say("M\t%s\n", named(path));
  return r;
}

int access(const char *path, int mode) {
  static int (*real)(const char *, int);
  if (!real) real = dlsym(RTLD_NEXT, "access");
  return looked(path, real(path, mode));
}

int __xstat(int ver, const char *path, struct stat *st) {
  static int (*real)(int, const char *, struct stat *);
  if (!real) real = dlsym(RTLD_NEXT, "__xstat");
  return looked(path, real(ver, path, st));
}

int stat(const char *path, struct stat *st) {
  static int (*real)(const char *, struct stat *);
  if (!real) real = dlsym(RTLD_NEXT, "stat");
  return looked(path, real(path, st));
}
