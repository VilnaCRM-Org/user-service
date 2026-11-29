<?php

declare(strict_types=1);

namespace App\Shared\Application\OpenApi\Factory\Endpoint;

use ApiPlatform\OpenApi\Model;
use ApiPlatform\OpenApi\OpenApi;
use App\User\Domain\Contract\AvatarStorageInterface;
use ArrayObject;
use Symfony\Component\HttpFoundation\Response as HttpResponse;

final class AvatarServeEndpointFactory implements EndpointFactoryInterface
{
    private const KEY_EXAMPLE = '0123456789abcdef0123456789abcdef.webp';
    private const SUMMARY = 'Serves a profile photo';
    private const DESCRIPTION = 'Public. Returns the stored 512x512 WebP image. Only the local '
        . 'storage driver serves it (404 with s3, where avatarUrl points at the CDN).';

    private string $endpointUri = '/avatars/{key}';

    public function __construct(string $apiPrefix)
    {
        $this->endpointUri = $apiPrefix . $this->endpointUri;
    }

    #[\Override]
    public function createEndpoint(OpenApi $openApi): void
    {
        $openApi->getPaths()->addPath($this->endpointUri, $this->createPathItem());
    }

    private function createPathItem(): Model\PathItem
    {
        return new Model\PathItem(
            summary: self::SUMMARY,
            description: self::DESCRIPTION,
            get: $this->createOperation(),
        );
    }

    private function createOperation(): Model\Operation
    {
        return new Model\Operation(
            operationId: 'avatar_serve_get',
            summary: self::SUMMARY,
            description: 'Serves the re-encoded image stored under a server-generated key.',
            tags: ['User'],
            parameters: [$this->createKeyParameter()],
            responses: [
                HttpResponse::HTTP_OK => $this->createImageResponse(),
                HttpResponse::HTTP_NOT_FOUND => $this->createNotFoundResponse(),
                HttpResponse::HTTP_SERVICE_UNAVAILABLE => $this->createUnavailableResponse(),
            ],
            security: [],
        );
    }

    private function createKeyParameter(): Model\Parameter
    {
        return new Model\Parameter(
            name: 'key',
            in: 'path',
            description: 'Server-generated avatar object key.',
            required: true,
            schema: [
                'type' => 'string',
                'pattern' => '^' . AvatarStorageInterface::KEY_PATTERN . '$',
            ],
            example: self::KEY_EXAMPLE,
        );
    }

    private function createImageResponse(): Model\Response
    {
        return new Model\Response(
            description: 'The avatar image.',
            content: new ArrayObject([
                'image/webp' => new Model\MediaType(
                    schema: new ArrayObject(['type' => 'string', 'format' => 'binary']),
                ),
            ]),
            headers: new ArrayObject([
                'Cache-Control' => [
                    'description' => 'Cache control policy.',
                    'schema' => ['type' => 'string'],
                    'example' => 'public, max-age=86400, immutable',
                ],
            ]),
        );
    }

    private function createNotFoundResponse(): Model\Response
    {
        return new Model\Response(
            description: 'No avatar is stored under this key.',
            content: $this->createProblemContent(
                HttpResponse::HTTP_NOT_FOUND,
                'Avatar not found.'
            ),
        );
    }

    private function createUnavailableResponse(): Model\Response
    {
        return new Model\Response(
            description: 'The avatar storage is temporarily unavailable.',
            content: $this->createProblemContent(
                HttpResponse::HTTP_SERVICE_UNAVAILABLE,
                'Avatar storage is temporarily unavailable.'
            ),
            headers: new ArrayObject([
                'Cache-Control' => [
                    'description' => 'Cache control policy.',
                    'schema' => ['type' => 'string'],
                    'example' => 'no-store',
                ],
            ]),
        );
    }

    /**
     * @return ArrayObject<string, Model\MediaType>
     */
    private function createProblemContent(int $status, string $detail): ArrayObject
    {
        return new ArrayObject([
            'application/problem+json' => new Model\MediaType(
                schema: new ArrayObject($this->createProblemSchema()),
                example: [
                    'type' => '/errors/' . $status,
                    'title' => 'An error occurred',
                    'detail' => $detail,
                    'status' => $status,
                ],
            ),
        ]);
    }

    /**
     * @return array<string, string|array<string, array<string, string>|string>>
     */
    private function createProblemSchema(): array
    {
        return [
            'type' => 'object',
            'properties' => [
                'type' => ['type' => 'string'],
                'title' => ['type' => 'string'],
                'detail' => ['type' => 'string'],
                'status' => ['type' => 'integer'],
            ],
            'required' => ['type', 'title', 'detail', 'status'],
        ];
    }
}
