// One anonymous, process-shared BGRA slot. The name is removed before the
// descriptor is inherited, so even an interrupted render leaves no files.
#include <errno.h>
#include <fcntl.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <unistd.h>

// A project's output directory must still be new at the instant we make
// all movies visible. Plain rename can replace a concurrently created folder.
int tf_install_directory(const char *from, const char *to) {
    return renamex_np(from, to, RENAME_EXCL);
}

int tf_slot(size_t length) {
    char name[32];
    snprintf(name, sizeof(name), "/tf-%08x%08x%08x", arc4random(), arc4random(), arc4random());
    int fd = shm_open(name, O_CREAT | O_EXCL | O_RDWR, 0600);
    if (fd < 0) return -1;
    if (shm_unlink(name) || ftruncate(fd, (off_t)length)) {
        close(fd);
        return -1;
    }
    return fd;
}

void *tf_map_slot(int fd, size_t length, bool write) {
    struct stat info;
    if (fstat(fd, &info)) return NULL;
    if (info.st_size < (off_t)length) {
        errno = EINVAL;
        return NULL;
    }
    void *ptr = mmap(NULL, length, write ? PROT_WRITE | PROT_READ : PROT_READ, MAP_SHARED, fd, 0);
    return ptr == MAP_FAILED ? NULL : ptr;
}

void tf_unmap_slot(void *ptr, size_t length) {
    munmap(ptr, length);
}
