<?php

declare(strict_types=1);

namespace App\Shared\Application\EventListener;

use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpKernel\Event\RequestEvent;
use Symfony\Component\HttpKernel\Exception\HttpException;
use Symfony\Component\HttpKernel\HttpKernelInterface;

final readonly class RequestBodySizeLimitListener
{
    private const AVATAR_UPLOAD_PATH_PATTERN = '#^/api/users/[^/]+/avatar$#';
    private const MULTIPART_OVERHEAD_BYTES = 1_048_576;

    /**
     * @param int $maxUploadFileBytes largest avatar file accepted by the image validation;
     *                                the avatar upload route may carry that file plus
     *                                multipart overhead
     */
    public function __construct(
        private int $maxBodySizeBytes = 65_536,
        private int $maxUploadFileBytes = 0
    ) {
    }

    public function __invoke(RequestEvent $event): void
    {
        if ($event->getRequestType() !== HttpKernelInterface::MAIN_REQUEST) {
            return;
        }

        $request = $event->getRequest();
        if ($this->isBodyTooLarge($request, $this->resolveLimit($request))) {
            throw new HttpException(413, 'Request body too large.');
        }
    }

    private function resolveLimit(Request $request): int
    {
        $isAvatarUpload = $request->isMethod('POST')
            && preg_match(self::AVATAR_UPLOAD_PATH_PATTERN, $request->getPathInfo()) === 1;

        return $isAvatarUpload
            ? max(
                $this->maxBodySizeBytes,
                $this->maxUploadFileBytes + self::MULTIPART_OVERHEAD_BYTES
            )
            : $this->maxBodySizeBytes;
    }

    private function isBodyTooLarge(Request $request, int $limit): bool
    {
        $contentLength = $request->headers->get('Content-Length');
        if ($contentLength !== null && (int) $contentLength > $limit) {
            return true;
        }

        $content = $request->getContent();

        return strlen($content) > $limit;
    }
}
