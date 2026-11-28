<?php

declare(strict_types=1);

namespace App\Shared\Application\Factory;

use InvalidArgumentException;

/**
 * Builds absolute links to the frontend (e-mail buttons and the like).
 *
 * The origin comes from FRONTEND_BASE_URL, never from API_BASE_URL: the API
 * host serves no pages, and API_BASE_URL also builds the OAuth callbacks.
 */
final readonly class FrontendUrlFactory
{
    private string $baseUrl;

    public function __construct(string $frontendBaseUrl)
    {
        $baseUrl = rtrim(trim($frontendBaseUrl), '/');

        if (!$this->isOrigin($baseUrl)) {
            throw new InvalidArgumentException(
                'FRONTEND_BASE_URL must be an http(s) origin, e.g. https://app.example.com'
            );
        }

        $this->baseUrl = $baseUrl;
    }

    /**
     * @param array<string, string> $query
     */
    public function create(string $path, array $query = []): string
    {
        $url = $this->baseUrl . $path;

        if ($query === []) {
            return $url;
        }

        return $url . '?' . http_build_query($query, '', '&', PHP_QUERY_RFC1738);
    }

    private function isOrigin(string $url): bool
    {
        if (preg_match('/[\\\\\s]/', $url) === 1) {
            return false;
        }

        $parts = parse_url($url);

        return is_array($parts)
            && $this->hasHttpSchemeAndHost($parts)
            && $this->hasOnlyOriginParts($parts)
            && preg_match('/[?#@]/', $url) !== 1;
    }

    /**
     * @param array<string, int|string> $parts
     */
    private function hasHttpSchemeAndHost(array $parts): bool
    {
        return in_array($parts['scheme'] ?? '', ['http', 'https'], true)
            && ($parts['host'] ?? '') !== '';
    }

    /**
     * @param array<string, int|string> $parts
     */
    private function hasOnlyOriginParts(array $parts): bool
    {
        return array_diff_key(
            $parts,
            array_flip(['scheme', 'host', 'port'])
        ) === [];
    }
}
