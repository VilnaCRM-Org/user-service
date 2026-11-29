<?php

declare(strict_types=1);

namespace App\User\Infrastructure\Factory;

use Aws\S3\S3Client;

/**
 * Builds the S3 client of the avatar store. An empty endpoint means AWS itself; a value points
 * the client at an S3-compatible store. Credentials are resolved lazily by the SDK default chain.
 */
final readonly class S3ClientFactory
{
    public function __construct(
        private string $region,
        private string $endpoint,
        private bool $usePathStyle
    ) {
    }

    public function create(): S3Client
    {
        $config = [
            'version' => 'latest',
            'region' => $this->region,
            'use_path_style_endpoint' => $this->usePathStyle,
        ];

        if ($this->endpoint !== '') {
            $config['endpoint'] = $this->endpoint;
        }

        return new S3Client($config);
    }
}
